package modulekit

import (
	"maps"

	"github.com/aedst/server/internal/platform/httpserver"
)

// AnyUser returns the Roles entries that open every procedure of the named
// services ("aedst.tasks.v1.TasksService", the generated *ServiceName
// constant) to any signed-in caller. The access policy is deny-by-default:
// a user-facing service must say so here, or startup fails
// (httpserver.ValidateRolePolicyCoverage) and the RPC is refused at runtime.
// Ownership is still the module's job: "any user" means "authenticated", not
// "may see every row".
func AnyUser(services ...string) map[string][]string {
	out := make(map[string][]string, len(services))
	for _, s := range services {
		out["/"+s+"/*"] = []string{httpserver.Authenticated}
	}
	return out
}

// Roles merges role maps into one Module.Roles value; a later map wins on the
// same key, as AEDST_ROLE_POLICY wins over the module defaults.
func Roles(parts ...map[string][]string) map[string][]string {
	out := map[string][]string{}
	for _, p := range parts {
		maps.Copy(out, p)
	}
	return out
}
