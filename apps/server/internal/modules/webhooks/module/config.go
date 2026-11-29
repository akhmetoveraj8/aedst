package module

import (
	"encoding/base64"
	"errors"
	"fmt"
	"strconv"
	"strings"

	"github.com/aedst/server/internal/platform/config"
)

// Config configures outbound webhooks. Disabled by default: WebhooksService
// answers FAILED_PRECONDITION, no event is fanned out and nothing is sent. It is
// parsed and validated at startup (modulekit.Module.Config).
type Config struct {
	Enabled bool `env:"AEDST_WEBHOOKS_ENABLED" envDefault:"false"`
	// SecretKey is the AES-256 key that seals endpoint signing secrets at rest:
	// 32 random bytes in base64, optionally prefixed with its version
	// ("2:<base64>", 1 to 255; no prefix means version 1). New secrets are
	// sealed with this key. Required when enabled.
	SecretKey string `env:"AEDST_WEBHOOKS_SECRET_KEY" envDefault:""`
	// PreviousSecretKeys are older keys ("<version>:<base64>"), kept only to open
	// secrets sealed before a key rotation. Rotating the key: give the new key
	// the next version in SecretKey and move the old one here.
	PreviousSecretKeys []string `env:"AEDST_WEBHOOKS_PREVIOUS_SECRET_KEYS" envSeparator:"," envDefault:""`
	// AllowedHosts restricts deliveries to these hosts (exact, or a
	// ".example.com" suffix). Empty allows any host with a public address.
	AllowedHosts []string `env:"AEDST_WEBHOOKS_ALLOWED_HOSTS" envSeparator:"," envDefault:""`
	// DisableAfterFailures disables an endpoint after this many failed
	// deliveries in a row (rejected by the receiver, or every retry used up).
	DisableAfterFailures int `env:"AEDST_WEBHOOKS_DISABLE_AFTER_FAILURES" envDefault:"5"`
	// DeliveryRetentionDays is how long the delivery log is kept. A delivery is
	// retried for about three weeks, so less than that drops rows still in flight.
	DeliveryRetentionDays int `env:"AEDST_WEBHOOKS_DELIVERY_RETENTION_DAYS" envDefault:"30"`
}

// keySize is the AES-256 key length.
const keySize = 32

// keySet is the sealing key set: current seals, every key in keys opens.
type keySet struct {
	current byte
	keys    map[byte][]byte
}

// Validate checks the configuration at startup; a disabled module needs nothing.
func (c Config) Validate(config.Env) error {
	if !c.Enabled {
		return nil
	}
	var errs []error
	if _, err := c.secretKeys(); err != nil {
		errs = append(errs, fmt.Errorf("AEDST_WEBHOOKS_ENABLED requires a valid sealing key: %w", err))
	}
	if c.DisableAfterFailures <= 0 || c.DeliveryRetentionDays <= 0 {
		errs = append(errs, errors.New("AEDST_WEBHOOKS_DISABLE_AFTER_FAILURES and AEDST_WEBHOOKS_DELIVERY_RETENTION_DAYS must be positive"))
	}
	return errors.Join(errs...)
}

// secretKeys parses SecretKey and PreviousSecretKeys. Errors never contain key
// material.
func (c Config) secretKeys() (keySet, error) {
	if c.SecretKey == "" {
		return keySet{}, errors.New("AEDST_WEBHOOKS_SECRET_KEY is empty")
	}
	version, key, err := parseKey(c.SecretKey, true)
	if err != nil {
		return keySet{}, fmt.Errorf("AEDST_WEBHOOKS_SECRET_KEY %w", err)
	}
	out := keySet{current: version, keys: map[byte][]byte{version: key}}
	for _, raw := range c.PreviousSecretKeys {
		if strings.TrimSpace(raw) == "" {
			continue
		}
		v, k, err := parseKey(raw, false)
		if err != nil {
			return keySet{}, fmt.Errorf("AEDST_WEBHOOKS_PREVIOUS_SECRET_KEYS %w", err)
		}
		if _, dup := out.keys[v]; dup {
			return keySet{}, fmt.Errorf("AEDST_WEBHOOKS_PREVIOUS_SECRET_KEYS repeats key version %d", v)
		}
		out.keys[v] = k
	}
	return out, nil
}

// parseKey reads "[<version>:]<base64>"; the version may be omitted (meaning 1)
// only where versionOptional is set.
func parseKey(raw string, versionOptional bool) (byte, []byte, error) {
	raw = strings.TrimSpace(raw)
	version := 1
	if prefix, rest, ok := strings.Cut(raw, ":"); ok {
		v, err := strconv.Atoi(prefix)
		if err != nil || v < 1 || v > 255 {
			return 0, nil, errors.New("has a key version outside 1..255")
		}
		version, raw = v, rest
	} else if !versionOptional {
		return 0, nil, errors.New("entries need the form <version>:<base64>")
	}
	key, err := base64.StdEncoding.DecodeString(raw)
	if err != nil || len(key) != keySize {
		return 0, nil, errors.New("must be 32 bytes in standard base64")
	}
	return byte(version), key, nil
}
