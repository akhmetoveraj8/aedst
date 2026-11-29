package module

import (
	"bytes"
	"encoding/base64"
	"strings"
	"testing"

	"github.com/aedst/server/internal/platform/config"
)

func webhookKey(fill byte) string {
	return base64.StdEncoding.EncodeToString(bytes.Repeat([]byte{fill}, keySize))
}

func TestConfig_Validate(t *testing.T) {
	enabled := func(mutate func(*Config)) Config {
		c := Config{Enabled: true, SecretKey: webhookKey(1), DisableAfterFailures: 5, DeliveryRetentionDays: 30}
		if mutate != nil {
			mutate(&c)
		}
		return c
	}
	tests := []struct {
		name    string
		cfg     Config
		wantErr string
	}{
		{"disabled needs nothing", Config{SecretKey: "bogus"}, ""},
		{"valid", enabled(nil), ""},
		{"versioned key with a previous one", enabled(func(w *Config) {
			w.SecretKey, w.PreviousSecretKeys = "2:"+webhookKey(2), []string{"1:" + webhookKey(1)}
		}), ""},
		{"missing key", enabled(func(w *Config) { w.SecretKey = "" }), "AEDST_WEBHOOKS_SECRET_KEY"},
		{"short key", enabled(func(w *Config) { w.SecretKey = base64.StdEncoding.EncodeToString([]byte("short")) }), "32 bytes"},
		{"version out of range", enabled(func(w *Config) { w.SecretKey = "256:" + webhookKey(1) }), "1..255"},
		{"previous key without a version", enabled(func(w *Config) { w.PreviousSecretKeys = []string{webhookKey(2)} }), "<version>:<base64>"},
		{"previous key repeats the current version", enabled(func(w *Config) { w.PreviousSecretKeys = []string{"1:" + webhookKey(2)} }), "repeats key version 1"},
		{"zero failure threshold", enabled(func(w *Config) { w.DisableAfterFailures = 0 }), "AEDST_WEBHOOKS_DISABLE_AFTER_FAILURES"},
		{"zero retention", enabled(func(w *Config) { w.DeliveryRetentionDays = 0 }), "AEDST_WEBHOOKS_DELIVERY_RETENTION_DAYS"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			err := tt.cfg.Validate(config.EnvProduction)
			switch {
			case tt.wantErr == "" && err != nil:
				t.Fatalf("Validate() = %v, want nil", err)
			case tt.wantErr != "" && (err == nil || !strings.Contains(err.Error(), tt.wantErr)):
				t.Fatalf("Validate() = %v, want error containing %q", err, tt.wantErr)
			}
		})
	}
}

func TestConfig_SecretKeysNeverEchoKeyMaterial(t *testing.T) {
	bad := "1:" + strings.Repeat("A", 20)
	_, err := Config{SecretKey: bad}.secretKeys()
	if err == nil || strings.Contains(err.Error(), "AAAA") {
		t.Fatalf("secretKeys() error = %v, want an error without key material", err)
	}
	keys, err := Config{SecretKey: "3:" + webhookKey(3), PreviousSecretKeys: []string{"2:" + webhookKey(2), " "}}.secretKeys()
	if err != nil || keys.current != 3 || len(keys.keys) != 2 {
		t.Fatalf("secretKeys() = %+v, %v; want current 3 and two keys", keys.current, err)
	}
}
