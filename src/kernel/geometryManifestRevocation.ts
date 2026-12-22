import { sha256Hex } from '../core/sha256'

export interface GeometryManifestRevocationRecord {
  readonly schemaVersion: 1
  readonly epoch: number
  readonly manifestDigest: string
  readonly reason: string
  readonly effectiveAt: string
  readonly authority: string
  readonly attestationSha256: string
}

export interface GeometryManifestRevocationSnapshot {
  readonly epoch: number
  readonly revokedManifestDigests: readonly string[]
}

function revocationAttestationPreimage(record: Omit<GeometryManifestRevocationRecord, 'attestationSha256'>): string {
  return [
    'geometry-manifest-revocation-v1',
    record.schemaVersion,
    record.epoch,
    record.manifestDigest,
    record.reason,
    record.effectiveAt,
    record.authority,
  ].join('\0')
}

export function createGeometryManifestRevocationRecord(
  record: Omit<GeometryManifestRevocationRecord, 'schemaVersion' | 'attestationSha256'>,
): GeometryManifestRevocationRecord {
  const unsigned = { schemaVersion: 1 as const, ...record }
  return Object.freeze({
    ...unsigned,
    attestationSha256: sha256Hex(revocationAttestationPreimage(unsigned)),
  })
}

/**
 * Process-local monotonic policy. Remote records must be authenticated by the
 * embedding host before they are passed here; the attestation protects exact
 * record integrity after that trust boundary.
 */
export class GeometryManifestRevocationRegistry {
  private epoch = 0
  private readonly revoked = new Set<string>()
  private readonly records: GeometryManifestRevocationRecord[] = []

  constructor(records: readonly GeometryManifestRevocationRecord[] = []) {
    records.forEach(record => this.apply(record))
  }

  apply(record: GeometryManifestRevocationRecord): void {
    if (record.schemaVersion !== 1 || !Number.isSafeInteger(record.epoch) || record.epoch !== this.epoch + 1) {
      throw new TypeError('Geometry revocation epochs must be consecutive positive integers')
    }
    if (
      !/^[a-f0-9]{64}$/.test(record.manifestDigest) ||
      !record.reason.trim() ||
      record.reason.length > 512 ||
      !record.authority.trim() ||
      record.authority.length > 128 ||
      !Number.isFinite(Date.parse(record.effectiveAt))
    ) {
      throw new TypeError('Geometry revocation record is malformed')
    }
    const expected = sha256Hex(
      revocationAttestationPreimage({
        schemaVersion: 1,
        epoch: record.epoch,
        manifestDigest: record.manifestDigest,
        reason: record.reason,
        effectiveAt: record.effectiveAt,
        authority: record.authority,
      }),
    )
    if (record.attestationSha256 !== expected) {
      throw new TypeError('Geometry revocation record attestation does not match its fields')
    }
    this.epoch = record.epoch
    this.revoked.add(record.manifestDigest)
    this.records.push(Object.freeze({ ...record }))
  }

  snapshot(): GeometryManifestRevocationSnapshot {
    return Object.freeze({
      epoch: this.epoch,
      revokedManifestDigests: Object.freeze([...this.revoked].sort()),
    })
  }

  history(): readonly GeometryManifestRevocationRecord[] {
    return Object.freeze([...this.records])
  }
}
