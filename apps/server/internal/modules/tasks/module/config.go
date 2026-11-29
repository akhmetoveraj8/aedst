package module

import (
	"errors"

	"github.com/aedst/server/internal/platform/config"
)

// Config tunes the tasks module. It is parsed and validated at startup
// (modulekit.Module.Config).
type Config struct {
	// DueSoonLeadMinutes is how long before a task's due date TASK_DUE_SOON fires.
	DueSoonLeadMinutes int `env:"AEDST_TASKS_DUE_SOON_LEAD_MINUTES" envDefault:"60"`
}

// Validate checks the configuration at startup.
func (c Config) Validate(config.Env) error {
	if c.DueSoonLeadMinutes < 0 {
		return errors.New("AEDST_TASKS_DUE_SOON_LEAD_MINUTES must not be negative")
	}
	return nil
}
