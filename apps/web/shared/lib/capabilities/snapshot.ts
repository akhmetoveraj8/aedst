import type { GetCapabilitiesResponse } from "@/shared/api/connect/generated/aedst/capabilities/v1/capabilities_pb";
import { UpdateStatus } from "@/shared/api/connect/generated/aedst/capabilities/v1/capabilities_pb";
import type { CapabilitySnapshot } from "@/shared/lib/capabilities/evaluate";
import { isRecord } from "@/shared/lib/utils/is-record";

const PLATFORM = "web";

type UpdateStatusName = CapabilitySnapshot["updateStatus"];

/** Partial: proto3 enums are open, so a newer server can send a value this build does not know. */
const UPDATE_STATUS: Partial<Record<UpdateStatus, UpdateStatusName>> = {
  [UpdateStatus.UNSPECIFIED]: "unspecified",
  [UpdateStatus.CURRENT]: "current",
  [UpdateStatus.RECOMMENDED]: "recommended",
};

const UPDATE_STATUS_NAMES: readonly UpdateStatusName[] = [
  "unspecified",
  "current",
  "recommended",
];

function isUpdateStatusName(value: unknown): value is UpdateStatusName {
  return UPDATE_STATUS_NAMES.some((name) => name === value);
}

export function toSnapshot(
  response: GetCapabilitiesResponse,
  now: number = Date.now(),
): CapabilitySnapshot {
  const features: CapabilitySnapshot["features"] = Object.fromEntries(
    Object.entries(response.features).map(([name, feature]) => [
      name,
      {
        enabled: feature.enabled,
        // The typed proto field; "" means no requirement.
        requiredClientVersion: feature.requiredClientVersion || undefined,
      },
    ]),
  );
  const window = response.clients[PLATFORM];
  return {
    features,
    updateStatus: UPDATE_STATUS[response.updateStatus] ?? "unspecified",
    minimum: window?.minimum ?? "",
    recommended: window?.recommended ?? "",
    fetchedAt: now,
  };
}

/** Rejects anything that is not a snapshot (a corrupt or older cache entry). */
export function parseSnapshot(raw: unknown): CapabilitySnapshot | null {
  if (!isRecord(raw)) {
    return null;
  }
  const {
    features: rawFeatures,
    fetchedAt,
    updateStatus,
    minimum,
    recommended,
  } = raw;
  if (!isRecord(rawFeatures) || typeof fetchedAt !== "number") {
    return null;
  }
  const features: CapabilitySnapshot["features"] = Object.fromEntries(
    Object.entries(rawFeatures).flatMap(([name, feature]) => {
      if (!isRecord(feature) || typeof feature["enabled"] !== "boolean") {
        return [];
      }
      const requiredClientVersion = feature["requiredClientVersion"];
      return [
        [
          name,
          {
            enabled: feature["enabled"],
            requiredClientVersion:
              typeof requiredClientVersion === "string"
                ? requiredClientVersion
                : undefined,
          },
        ],
      ];
    }),
  );
  return {
    features,
    updateStatus: isUpdateStatusName(updateStatus)
      ? updateStatus
      : "unspecified",
    minimum: typeof minimum === "string" ? minimum : "",
    recommended: typeof recommended === "string" ? recommended : "",
    fetchedAt,
  };
}
