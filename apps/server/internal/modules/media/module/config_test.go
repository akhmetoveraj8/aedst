package module

import (
	"testing"

	"github.com/aedst/server/internal/platform/config"
)

func TestConfig_Validate(t *testing.T) {
	if err := (Config{MaxImageBytes: 1, PendingUploadTTLHours: 24}).Validate(config.EnvProduction); err != nil {
		t.Fatalf("valid limits were rejected: %v", err)
	}
	if err := (Config{MaxVideoBytes: -1}).Validate(config.EnvDevelopment); err == nil {
		t.Fatal("a negative limit must fail startup")
	}
}
