// Package pgids converts between the domain id (internal/shared/ids.ID) and the
// pgx value sqlc generates for a UUID column (pgtype.UUID). It is the one copy
// of these conversions for every module's repositories; a module never writes
// its own.
package pgids

import (
	"github.com/jackc/pgx/v5/pgtype"

	"github.com/aedst/server/internal/shared/ids"
)

// Max is the greatest UUID: the open cursor of a keyset page ordered by id
// descending ("before everything").
var Max = pgtype.UUID{Bytes: [16]byte{0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff}, Valid: true}

// UUID is id as a column value; the nil id is SQL NULL.
func UUID(id ids.ID) pgtype.UUID { return pgtype.UUID{Bytes: id, Valid: !id.IsNil()} }

// Key is id as a NOT NULL value even when it is the nil id (the all-zero
// UUID): for a keyset cursor position, where NULL would compare as unknown and
// silently return an empty page.
func Key(id ids.ID) pgtype.UUID { return pgtype.UUID{Bytes: id, Valid: true} }

// UUIDPtr is *id as a column value; nil (or the nil id) is SQL NULL.
func UUIDPtr(id *ids.ID) pgtype.UUID {
	if id == nil {
		return pgtype.UUID{}
	}
	return UUID(*id)
}

// ID is the id in a column value; SQL NULL is the nil id.
func ID(u pgtype.UUID) ids.ID {
	if !u.Valid {
		return ids.Nil
	}
	return ids.ID(u.Bytes)
}

// IDPtr is the id in a nullable column value; SQL NULL is nil.
func IDPtr(u pgtype.UUID) *ids.ID {
	if !u.Valid {
		return nil
	}
	id := ids.ID(u.Bytes)
	return &id
}

// UUIDs converts a list of ids for an array parameter (uuid[]).
func UUIDs(in []ids.ID) []pgtype.UUID {
	out := make([]pgtype.UUID, len(in))
	for i, id := range in {
		out[i] = UUID(id)
	}
	return out
}

// IDs converts the values of a uuid[] result.
func IDs(in []pgtype.UUID) []ids.ID {
	out := make([]ids.ID, len(in))
	for i, u := range in {
		out[i] = ID(u)
	}
	return out
}
