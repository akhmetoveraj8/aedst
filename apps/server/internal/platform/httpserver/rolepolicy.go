package httpserver

import (
	"errors"
	"fmt"
	"maps"
	"slices"
	"strings"

	"google.golang.org/protobuf/reflect/protoreflect"
)

// ParseRolePolicy turns the configured form of the access policy — procedure ->
// "alternative|alternative|…" (AEDST_ROLE_POLICY) — into the map RoleInterceptor
// enforces. An alternative is a role name ("admin"), an OAuth scope
// ("scope:tasks.operator") or a conjunction joined with "+"
// ("internal+scope:events.ingest"); the caller must satisfy one alternative.
// A malformed alternative is an error, so a typo fails the deploy.
func ParseRolePolicy(raw map[string]string) (map[string][]string, error) {
	policy := make(map[string][]string, len(raw))
	var errs []error
	for procedure, spec := range raw {
		var roles []string
		for role := range strings.SplitSeq(spec, "|") {
			if role = strings.TrimSpace(role); role != "" {
				if _, err := parseAlternative(role); err != nil {
					errs = append(errs, fmt.Errorf("role policy for %q: %w", procedure, err))
					continue
				}
				roles = append(roles, role)
			}
		}
		if len(roles) == 0 {
			errs = append(errs, fmt.Errorf("role policy for %q names no role", procedure))
			continue
		}
		slices.Sort(roles)
		policy[strings.TrimSpace(procedure)] = slices.Compact(roles)
	}
	return policy, errors.Join(errs...)
}

// ProceduresOf lists the full procedure names ("/pkg.Service/Method") of the
// given services, taken from their protobuf descriptors so the list can never
// drift from the API.
func ProceduresOf(files ...protoreflect.FileDescriptor) map[string]bool {
	procedures := map[string]bool{}
	for _, file := range files {
		services := file.Services()
		for i := range services.Len() {
			service := services.Get(i)
			methods := service.Methods()
			for j := range methods.Len() {
				procedures["/"+string(service.FullName())+"/"+string(methods.Get(j).Name())] = true
			}
		}
	}
	return procedures
}

// ValidateRolePolicy rejects a policy that would silently protect nothing: a
// procedure that does not exist (a typo would leave the real RPC open), or a
// public one (which has no identity to check roles against). A service
// wildcard ("/pkg.Service/*") must match at least one known procedure and no
// public one. It runs at startup, so a bad policy fails the deploy instead of
// failing open in production.
func ValidateRolePolicy(policy map[string][]string, known, public map[string]bool) error {
	var errs []error
	for procedure, specs := range policy {
		for _, spec := range specs {
			if _, err := parseAlternative(spec); err != nil {
				errs = append(errs, fmt.Errorf("role policy for %q: %w", procedure, err))
			}
		}
		if prefix, ok := strings.CutSuffix(procedure, "/*"); ok {
			matched := false
			for p := range known {
				if strings.HasPrefix(p, prefix+"/") {
					matched = true
					if public[p] {
						errs = append(errs, fmt.Errorf("role policy %q covers public procedure %q: it has no authenticated caller to check", procedure, p))
					}
				}
			}
			if !matched {
				errs = append(errs, fmt.Errorf("role policy names unknown service %q (services look like /aedst.admin.v1.AdminService/*)", procedure))
			}
			continue
		}
		switch {
		case !known[procedure]:
			errs = append(errs, fmt.Errorf("role policy names unknown procedure %q (procedures look like /aedst.tasks.v1.TasksService/DeleteTask)", procedure))
		case public[procedure]:
			errs = append(errs, fmt.Errorf("role policy names public procedure %q: it has no authenticated caller to check", procedure))
		}
	}
	return errors.Join(errs...)
}

// MergeRolePolicy returns defaults overlaid by configured: an entry in the
// environment replaces the built-in entry for the same key. Built-in defaults
// make sensitive services (AdminService) closed by default, so a deployment
// with an empty AEDST_ROLE_POLICY is not open to every signed-in user.
func MergeRolePolicy(defaults, configured map[string][]string) map[string][]string {
	out := make(map[string][]string, len(defaults)+len(configured))
	maps.Copy(out, defaults)
	maps.Copy(out, configured)
	return out
}

// ValidateRolePolicyCoverage enforces deny-by-default at startup: every known
// procedure must be public or covered by an exact or service-wildcard entry
// (Authenticated for "any signed-in user"). A procedure nobody declared would
// be refused at runtime by RoleInterceptor; failing the deploy names it
// instead, so a forgotten Roles entry is found by the first test run, not by
// a user.
func ValidateRolePolicyCoverage(policy map[string][]string, known, public map[string]bool) error {
	var missing []string
	for procedure := range known {
		if public[procedure] {
			continue
		}
		if _, ok := policy[procedure]; ok {
			continue
		}
		if i := strings.LastIndexByte(procedure, '/'); i > 0 {
			if _, ok := policy[procedure[:i]+"/*"]; ok {
				continue
			}
		}
		missing = append(missing, procedure)
	}
	if len(missing) == 0 {
		return nil
	}
	slices.Sort(missing)
	return fmt.Errorf("access policy is deny-by-default and these procedures are neither public nor covered by a role entry "+
		"(declare them in the module's Public or Roles, e.g. {\"/pkg.Service/*\": {%q}}): %s",
		Authenticated, strings.Join(missing, ", "))
}
