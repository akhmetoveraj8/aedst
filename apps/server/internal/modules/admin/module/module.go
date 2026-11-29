// Package module registers the admin module with the composition root
// (internal/platform/modulekit). Admin reads the other modules through their
// api/ packages (overview, task list), so it requires them and is set up last.
// It performs no other module's mutation itself: it is the auditor of the
// operator commands the owners offer (internal/platform/operator). Operator RPCs
// stay closed without any configuration: the module's built-in role policy.
package module

import (
	"context"
	"errors"
	"time"

	"github.com/riverqueue/river"
	"google.golang.org/protobuf/reflect/protoreflect"

	adminv1 "github.com/aedst/server/gen/go/aedst/admin/v1"
	adminv1connect "github.com/aedst/server/gen/go/aedst/admin/v1/adminv1connect"
	adminapi "github.com/aedst/server/internal/modules/admin/api"
	"github.com/aedst/server/internal/modules/admin/application"
	"github.com/aedst/server/internal/modules/admin/infrastructure/postgres"
	"github.com/aedst/server/internal/modules/admin/infrastructure/remote"
	adminjobs "github.com/aedst/server/internal/modules/admin/jobs"
	"github.com/aedst/server/internal/modules/admin/transport"
	mediaapi "github.com/aedst/server/internal/modules/media/api"
	notificationsapi "github.com/aedst/server/internal/modules/notifications/api"
	tasksapi "github.com/aedst/server/internal/modules/tasks/api"
	"github.com/aedst/server/internal/platform/modulekit"
	"github.com/aedst/server/internal/platform/retention"
)

const smallRequestBytes = 64 << 10

func init() {
	m := &adminModule{}
	modulekit.Register(modulekit.Module{
		Name:     "admin",
		Requires: []string{"media", "notifications", "tasks"},
		Files:    []protoreflect.FileDescriptor{adminv1.File_aedst_admin_v1_admin_proto},
		// An empty AEDST_ROLE_POLICY must not open AdminService to every signed-in
		// user. An entry for the same key in AEDST_ROLE_POLICY replaces it.
		Roles: DefaultRoles(),
		Retention: func(env *modulekit.Env) []retention.Policy {
			return []retention.Policy{{
				Name:      "admin.audit_log",
				Retention: time.Duration(env.Config.Retention.AuditDays) * 24 * time.Hour,
				Purge:     postgres.NewRepository(env.Self().JobsPool(), env.JobStats, env.Clock).Purge, // background work: jobs pool
			}}
		},
		Setup: m.setup,
		Mount: m.mount,
	})
}

type adminModule struct {
	r   *postgres.Repository
	svc adminapi.Service
}

// repo is the admin repository on the request pool: audit log, platform stats
// and the transaction runner. Built once; retention and Setup share it.
func (m *adminModule) repo(env *modulekit.Env) *postgres.Repository {
	if m.r == nil {
		m.r = postgres.NewRepository(env.Self().Pool(), env.JobStats, env.Clock)
	}
	return m.r
}

// setup wires the two halves of admin:
//
//   - reads: each composed module's read interface in process (modulekit.Lookup),
//     or admin's network client of it (AEDST_MODULE_<NAME>_URL). Media is
//     optional: without it the overview omits media;
//   - mutations: admin is the auditor of every operator command the owners offered
//     (env.OperatorCommands). Per invocation it takes the same-transaction path
//     when the owner shares this database (Self().SharesDatabaseWith) and the
//     audit-first path (pending entry + admin.apply job) otherwise.
func (m *adminModule) setup(_ context.Context, env *modulekit.Env) error {
	self := env.Self()
	repo := m.repo(env)
	repo.UseJobs(self.Jobs())

	var tasks application.TaskReader
	if t, ok := modulekit.Lookup[tasksapi.AdminService](env); ok {
		tasks = t
	} else {
		target, err := remoteTarget(env, "tasks")
		if err != nil {
			return err
		}
		tasks = remote.NewTasks(target)
	}
	var devices application.DeviceCounter
	if n, ok := modulekit.Lookup[notificationsapi.Broadcaster](env); ok {
		devices = n
	} else {
		target, err := remoteTarget(env, "notifications")
		if err != nil {
			return err
		}
		devices = remote.NewNotifications(target)
	}
	media, _ := modulekit.Lookup[mediaapi.Stats](env)

	// Every process registers every worker (River validates job kinds on insert).
	// It runs on the jobs pool, like every background worker.
	commands := env.OperatorCommands()
	jobsRepo := postgres.NewRepository(self.JobsPool(), env.JobStats, env.Clock)
	river.AddWorker(env.Workers, adminjobs.NewApplyWorker(application.NewApplier(jobsRepo, commands, env.Clock)))

	svc := application.NewService(application.Deps{
		Tasks:        tasks,
		Devices:      devices,
		Media:        media,
		Commands:     commands,
		SameDatabase: self.SharesDatabaseWith,
		Queue:        repo,
		Platform:     repo,
		Audit:        repo,
		Tx:           repo,
		Clock:        env.Clock,
	})
	// An owner's own operator RPC runs its command through admin too.
	commands.UseAuditor(svc)
	m.svc = svc
	return nil
}

// remoteTarget is where a composed module that this process does not host lives.
func remoteTarget(env *modulekit.Env, unit string) (modulekit.RemoteTarget, error) {
	url := env.Config.Topology.Remote[unit]
	if url == "" {
		return modulekit.RemoteTarget{}, errors.New("admin: " + unit + " is neither hosted here nor reachable (set its AEDST_MODULE_<NAME>_URL)")
	}
	return modulekit.RemoteTarget{Name: unit, BaseURL: url}, nil
}

func (m *adminModule) mount(_ *modulekit.Env, mt *modulekit.Mounter) error {
	modulekit.Mount(mt, adminv1connect.RegisterAdminServiceHandler, adminv1connect.AdminServiceHandler(transport.NewHandler(m.svc)), smallRequestBytes)
	return nil
}
