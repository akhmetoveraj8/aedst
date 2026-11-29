package module

import (
	"testing"

	"github.com/aedst/server/internal/platform/config"
)

func TestConfig_Validate(t *testing.T) {
	if err := (Config{DueSoonLeadMinutes: 60}).Validate(config.EnvProduction); err != nil {
		t.Fatalf("a positive lead time was rejected: %v", err)
	}
	if err := (Config{DueSoonLeadMinutes: -1}).Validate(config.EnvDevelopment); err == nil {
		t.Fatal("a negative lead time must fail startup")
	}
}
