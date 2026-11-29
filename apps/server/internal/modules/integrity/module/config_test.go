package module

import (
	"strings"
	"testing"

	"github.com/aedst/server/internal/platform/config"
)

func TestConfig_Validate(t *testing.T) {
	valid := Config{Enabled: true, AllowedPackages: []string{"a.b"}, MaxTokenAgeSeconds: 300, TimeoutSeconds: 10, MinDeviceLevel: "strong"}
	with := func(mutate func(*Config)) Config {
		c := valid
		mutate(&c)
		return c
	}
	tests := []struct {
		name    string
		cfg     Config
		env     config.Env
		wantErr string
	}{
		{"disabled needs nothing", Config{MinDeviceLevel: "bogus"}, config.EnvProduction, ""},
		{"valid", valid, config.EnvProduction, ""},
		{"enabled without packages", with(func(c *Config) { c.AllowedPackages = nil }), config.EnvDevelopment, "AEDST_INTEGRITY_ALLOWED_PACKAGES"},
		{"bad device level", with(func(c *Config) { c.MinDeviceLevel = "paranoid" }), config.EnvDevelopment, "AEDST_INTEGRITY_MIN_DEVICE_LEVEL"},
		{"zero timeout", with(func(c *Config) { c.TimeoutSeconds = 0 }), config.EnvDevelopment, "AEDST_INTEGRITY_*_SECONDS"},
		{"testing responses in production", with(func(c *Config) { c.AllowTestingResponses = true }), config.EnvProduction, "AEDST_INTEGRITY_ALLOW_TESTING_RESPONSES"},
		{"testing responses locally", with(func(c *Config) { c.AllowTestingResponses = true }), config.EnvDevelopment, ""},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			err := tt.cfg.Validate(tt.env)
			switch {
			case tt.wantErr == "" && err != nil:
				t.Fatalf("Validate() = %v, want nil", err)
			case tt.wantErr != "" && (err == nil || !strings.Contains(err.Error(), tt.wantErr)):
				t.Fatalf("Validate() = %v, want error containing %q", err, tt.wantErr)
			}
		})
	}
}
