package module

import (
	"strings"
	"testing"

	"github.com/aedst/server/internal/platform/config"
)

func TestConfig_Validate(t *testing.T) {
	enabled := func(mutate func(*Config)) Config {
		c := Config{
			Enabled: true, TeamID: "ABCDE12345", AllowedBundleIDs: []string{"com.example.app"},
			RateLimitPerMinute: 10, AssertionRateLimitPerMinute: 120, KeyRetentionDays: 365,
		}
		if mutate != nil {
			mutate(&c)
		}
		return c
	}
	tests := []struct {
		name    string
		cfg     Config
		env     config.Env
		wantErr string
	}{
		{"disabled needs nothing", Config{TeamID: "bogus"}, config.EnvProduction, ""},
		{"valid", enabled(nil), config.EnvProduction, ""},
		{"development allowed locally", enabled(func(a *Config) { a.AllowDevelopment = true }), config.EnvDevelopment, ""},
		{"missing team id", enabled(func(a *Config) { a.TeamID = "" }), config.EnvDevelopment, "AEDST_APPATTEST_TEAM_ID"},
		{"lower-case team id", enabled(func(a *Config) { a.TeamID = "abcde12345" }), config.EnvDevelopment, "AEDST_APPATTEST_TEAM_ID"},
		{"no bundle ids", enabled(func(a *Config) { a.AllowedBundleIDs = nil }), config.EnvDevelopment, "AEDST_APPATTEST_ALLOWED_BUNDLE_IDS"},
		{"negative rate limit", enabled(func(a *Config) { a.RateLimitPerMinute = -1 }), config.EnvDevelopment, "AEDST_APPATTEST_*_RATE_LIMIT_PER_MINUTE"},
		{"zero key retention", enabled(func(a *Config) { a.KeyRetentionDays = 0 }), config.EnvDevelopment, "AEDST_APPATTEST_KEY_RETENTION_DAYS"},
		{"development forbidden in production", enabled(func(a *Config) { a.AllowDevelopment = true }), config.EnvProduction, "AEDST_APPATTEST_ALLOW_DEVELOPMENT"},
		{"development forbidden in staging", enabled(func(a *Config) { a.AllowDevelopment = true }), config.EnvStaging, "AEDST_APPATTEST_ALLOW_DEVELOPMENT"},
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
