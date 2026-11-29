package module

import (
	"errors"
	"fmt"
	"strings"

	"github.com/aedst/server/internal/platform/config"
)

// Config configures Google Play Integrity verification (STANDARD API). Disabled
// by default: IntegrityService answers FAILED_PRECONDITION and nothing is
// contacted. It is parsed and validated at startup (modulekit.Module.Config).
type Config struct {
	Enabled bool `env:"AEDST_INTEGRITY_ENABLED" envDefault:"false"`
	// AllowedPackages are the accepted applicationIds (release, debug, ...).
	AllowedPackages []string `env:"AEDST_INTEGRITY_ALLOWED_PACKAGES" envSeparator:"," envDefault:""`
	// CredentialsJSON / CredentialsFile: a service-account key for the Cloud
	// project linked in Play Console. Both empty = Application Default Credentials.
	CredentialsJSON string `env:"AEDST_INTEGRITY_CREDENTIALS_JSON" envDefault:""`
	CredentialsFile string `env:"AEDST_INTEGRITY_CREDENTIALS_FILE" envDefault:""`
	// MaxTokenAgeSeconds is the freshness window; MaxFutureSkewSeconds how far
	// ahead of the server clock a token timestamp may be.
	MaxTokenAgeSeconds   int `env:"AEDST_INTEGRITY_MAX_TOKEN_AGE_SECONDS" envDefault:"300"`
	MaxFutureSkewSeconds int `env:"AEDST_INTEGRITY_MAX_FUTURE_SKEW_SECONDS" envDefault:"30"`
	// MinDeviceLevel: basic | device | strong.
	MinDeviceLevel string `env:"AEDST_INTEGRITY_MIN_DEVICE_LEVEL" envDefault:"device"`
	// RequirePlayRecognized demands appRecognitionVerdict PLAY_RECOGNIZED
	// (set false for sideloaded or internal builds).
	RequirePlayRecognized bool `env:"AEDST_INTEGRITY_REQUIRE_PLAY_RECOGNIZED" envDefault:"true"`
	// RequireLicensed demands appLicensingVerdict LICENSED (paid apps).
	RequireLicensed bool `env:"AEDST_INTEGRITY_REQUIRE_LICENSED" envDefault:"false"`
	// AllowTestingResponses accepts Play Console tester responses. Rejected in
	// production and staging.
	AllowTestingResponses bool `env:"AEDST_INTEGRITY_ALLOW_TESTING_RESPONSES" envDefault:"false"`
	// RateLimitPerMinute is the per-user verification budget (Google's decode
	// quota is shared by every user). 0 disables.
	RateLimitPerMinute int `env:"AEDST_INTEGRITY_RATE_LIMIT_PER_MINUTE" envDefault:"10"`
	// TimeoutSeconds bounds one call to Google.
	TimeoutSeconds int `env:"AEDST_INTEGRITY_TIMEOUT_SECONDS" envDefault:"10"`
}

// Validate checks the configuration at startup; a disabled module needs nothing.
func (c Config) Validate(deployment config.Env) error {
	if !c.Enabled {
		return nil
	}
	var errs []error
	if len(c.AllowedPackages) == 0 {
		errs = append(errs, errors.New("AEDST_INTEGRITY_ENABLED requires AEDST_INTEGRITY_ALLOWED_PACKAGES"))
	}
	if c.MaxTokenAgeSeconds <= 0 || c.MaxFutureSkewSeconds < 0 || c.RateLimitPerMinute < 0 || c.TimeoutSeconds <= 0 {
		errs = append(errs, errors.New("AEDST_INTEGRITY_*_SECONDS must be positive (skew and rate limit may be 0) and the rate limit must not be negative"))
	}
	switch strings.ToLower(c.MinDeviceLevel) {
	case "basic", "device", "strong":
	default:
		errs = append(errs, fmt.Errorf("AEDST_INTEGRITY_MIN_DEVICE_LEVEL %q must be basic, device or strong", c.MinDeviceLevel))
	}
	if deployment.IsDeployed() && c.AllowTestingResponses {
		errs = append(errs, fmt.Errorf("AEDST_INTEGRITY_ALLOW_TESTING_RESPONSES must be false in %s", deployment))
	}
	return errors.Join(errs...)
}
