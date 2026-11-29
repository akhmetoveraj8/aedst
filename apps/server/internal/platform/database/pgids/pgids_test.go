package pgids_test

import (
	"testing"

	"github.com/aedst/server/internal/platform/database/pgids"
	"github.com/aedst/server/internal/shared/ids"
)

func TestNilIDIsNullExceptAsAKey(t *testing.T) {
	if pgids.UUID(ids.Nil).Valid {
		t.Fatal("UUID(nil id) must be SQL NULL")
	}
	if k := pgids.Key(ids.Nil); !k.Valid || k.Bytes != [16]byte{} {
		t.Fatalf("Key(nil id) = %+v, want the all-zero UUID", k)
	}
	id := ids.New()
	if pgids.ID(pgids.UUID(id)) != id || pgids.ID(pgids.Key(id)) != id || *pgids.IDPtr(pgids.UUIDPtr(&id)) != id {
		t.Fatal("round trip lost the id")
	}
	if pgids.IDPtr(pgids.UUIDPtr(nil)) != nil {
		t.Fatal("nil pointer must stay nil")
	}
}
