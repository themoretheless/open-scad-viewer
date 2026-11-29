import { crc32 } from './openScadImport/parseOpenScadAmf'

const MAX_ZIP_PAYLOAD_BYTES = 64 * 1024 * 1024
const ZIP_UTF8_FLAG = 0x0800
const ZIP_VERSION = 20
const ZIP_DOS_DATE = 0x0021
const LOCAL_FILE_HEADER_SIG = 0x04034b50
const CENTRAL_DIR_HEADER_SIG = 0x02014b50
const EOCD_SIG = 0x06054b50

export interface ZipArchiveEntry {
  name: string
  data: Uint8Array
}

function normalizeEntryName(rawName: string): string {
  const normalized = rawName
    .replace(/\\/g, '/')
    .split('/')
    .map(segment => segment.trim())
    .filter(segment => segment.length > 0 && segment !== '.' && segment !== '..')
    .join('/')
  return normalized.length > 0 ? normalized : 'file'
}

function deduplicateEntryName(rawName: string, used: Set<string>): string {
  const basePath = normalizeEntryName(rawName)
  if (!used.has(basePath)) {
    used.add(basePath)
    return basePath
  }
  const slashIdx = basePath.lastIndexOf('/')
  const dir = slashIdx >= 0 ? basePath.slice(0, slashIdx + 1) : ''
  const file = slashIdx >= 0 ? basePath.slice(slashIdx + 1) : basePath
  const dotIdx = file.lastIndexOf('.')
  const stem = dotIdx > 0 ? file.slice(0, dotIdx) : file
  const ext = dotIdx > 0 ? file.slice(dotIdx) : ''
  let counter = 2
  while (true) {
    const candidate = `${dir}${stem}_${counter}${ext}`
    if (!used.has(candidate)) {
      used.add(candidate)
      return candidate
    }
    counter++
  }
}

/**
 * Packs files into an uncompressed (store mode) ZIP archive with UTF-8 filenames.
 */
export function buildZipArchive(entries: readonly ZipArchiveEntry[]): Uint8Array {
  const encoder = new TextEncoder()
  const usedNames = new Set<string>()
  const prepared: {
    nameBytes: Uint8Array
    data: Uint8Array
    crc: number
    offset: number
  }[] = []

  let payloadBytes = 0
  let localAreaSize = 0
  let centralDirSize = 0

  for (const entry of entries) {
    const name = deduplicateEntryName(entry.name, usedNames)
    const nameBytes = encoder.encode(name)
    const data = entry.data
    payloadBytes += data.byteLength
    if (payloadBytes > MAX_ZIP_PAYLOAD_BYTES) {
      throw new Error('ZIP archive payload exceeds 64 MiB limit')
    }
    const offset = localAreaSize
    localAreaSize += 30 + nameBytes.byteLength + data.byteLength
    centralDirSize += 46 + nameBytes.byteLength
    prepared.push({
      nameBytes,
      data,
      crc: crc32(data),
      offset,
    })
  }

  const totalSize = localAreaSize + centralDirSize + 22
  const out = new Uint8Array(totalSize)
  const view = new DataView(out.buffer)
  let pos = 0

  for (const item of prepared) {
    view.setUint32(pos, LOCAL_FILE_HEADER_SIG, true)
    view.setUint16(pos + 4, ZIP_VERSION, true)
    view.setUint16(pos + 6, ZIP_UTF8_FLAG, true)
    view.setUint16(pos + 8, 0, true) // store mode (no compression)
    view.setUint16(pos + 10, 0, true)
    view.setUint16(pos + 12, ZIP_DOS_DATE, true)
    view.setUint32(pos + 14, item.crc, true)
    view.setUint32(pos + 18, item.data.byteLength, true)
    view.setUint32(pos + 22, item.data.byteLength, true)
    view.setUint16(pos + 26, item.nameBytes.byteLength, true)
    view.setUint16(pos + 28, 0, true)
    out.set(item.nameBytes, pos + 30)
    pos += 30 + item.nameBytes.byteLength
    out.set(item.data, pos)
    pos += item.data.byteLength
  }

  const centralDirOffset = pos
  for (const item of prepared) {
    view.setUint32(pos, CENTRAL_DIR_HEADER_SIG, true)
    view.setUint16(pos + 4, ZIP_VERSION, true)
    view.setUint16(pos + 6, ZIP_VERSION, true)
    view.setUint16(pos + 8, ZIP_UTF8_FLAG, true)
    view.setUint16(pos + 10, 0, true)
    view.setUint16(pos + 12, 0, true)
    view.setUint16(pos + 14, ZIP_DOS_DATE, true)
    view.setUint32(pos + 16, item.crc, true)
    view.setUint32(pos + 20, item.data.byteLength, true)
    view.setUint32(pos + 24, item.data.byteLength, true)
    view.setUint16(pos + 28, item.nameBytes.byteLength, true)
    view.setUint16(pos + 30, 0, true)
    view.setUint16(pos + 32, 0, true)
    view.setUint16(pos + 34, 0, true)
    view.setUint16(pos + 36, 0, true)
    view.setUint32(pos + 38, 0, true)
    view.setUint32(pos + 42, item.offset, true)
    out.set(item.nameBytes, pos + 46)
    pos += 46 + item.nameBytes.byteLength
  }

  view.setUint32(pos, EOCD_SIG, true)
  view.setUint16(pos + 4, 0, true)
  view.setUint16(pos + 6, 0, true)
  view.setUint16(pos + 8, prepared.length, true)
  view.setUint16(pos + 10, prepared.length, true)
  view.setUint32(pos + 12, centralDirSize, true)
  view.setUint32(pos + 16, centralDirOffset, true)
  view.setUint16(pos + 20, 0, true)

  return out
}
