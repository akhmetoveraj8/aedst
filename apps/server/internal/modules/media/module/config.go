package module

import (
	"errors"

	"github.com/aedst/server/internal/platform/config"
)

// Config bounds uploads and processing. Object storage itself is platform
// configuration (AEDST_STORAGE_*). It is parsed and validated at startup
// (modulekit.Module.Config).
type Config struct {
	MaxImageBytes    int64 `env:"AEDST_MEDIA_MAX_IMAGE_BYTES" envDefault:"20971520"`
	MaxVideoBytes    int64 `env:"AEDST_MEDIA_MAX_VIDEO_BYTES" envDefault:"524288000"`
	MaxAudioBytes    int64 `env:"AEDST_MEDIA_MAX_AUDIO_BYTES" envDefault:"104857600"`
	MaxDocumentBytes int64 `env:"AEDST_MEDIA_MAX_DOCUMENT_BYTES" envDefault:"52428800"`
	// MaxImagePixels guards against decompression bombs.
	MaxImagePixels int64 `env:"AEDST_MEDIA_MAX_IMAGE_PIXELS" envDefault:"50000000"`
	// FFmpegPath / FFprobePath enable video posters and audio/video metadata.
	FFmpegPath  string `env:"AEDST_MEDIA_FFMPEG_PATH" envDefault:""`
	FFprobePath string `env:"AEDST_MEDIA_FFPROBE_PATH" envDefault:""`
	// ProcessTimeoutSeconds bounds one external ffmpeg/ffprobe invocation.
	ProcessTimeoutSeconds int `env:"AEDST_MEDIA_PROCESS_TIMEOUT_SECONDS" envDefault:"120"`
	// PendingUploadTTLHours is how long a PENDING_UPLOAD row (and any object
	// uploaded for it) lives before the retention job removes it.
	PendingUploadTTLHours int `env:"AEDST_MEDIA_PENDING_UPLOAD_TTL_HOURS" envDefault:"24"`
}

// Validate checks the configuration at startup.
func (c Config) Validate(config.Env) error {
	if c.MaxImageBytes < 0 || c.MaxVideoBytes < 0 || c.MaxAudioBytes < 0 || c.MaxDocumentBytes < 0 ||
		c.MaxImagePixels < 0 || c.ProcessTimeoutSeconds < 0 || c.PendingUploadTTLHours < 0 {
		return errors.New("AEDST_MEDIA_* limits must not be negative")
	}
	return nil
}
