/**
 * Public surface of the module: the only code outside \`src/modules/<id>\`
 * may import (besides \`manifest.ts\`). Keep it to what pages and the app
 * shell compose; everything else is internal (enforced by
 * shared/scripts/check-feature-boundaries.sh). Pages import the single-export
 * files in `entries/` instead: a Server Component importing this barrel pulls
 * the client chunks of every re-export into its route.
 */

export { TaskAttachments } from "@/modules/media/ui/task-attachments";
