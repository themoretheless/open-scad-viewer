import { describe, expect, it } from 'vitest'
import { crc32 } from '../src/exchange/openScadImport/parseOpenScadAmf'
import { buildZipArchive } from '../src/exchange/zipArchive'

interface ParsedZipEntry {
  name: string
  flags: number
  method: number
  crc: number
  compressedSize: number
  uncompressedSize: number
  data: Uint8Array
}

function parseZipEntries(zip: Uint8Array): { entries: ParsedZipEntry[]; eocdCount: number; centralCount: number } {
  const view = new DataView(zip.buffer, zip.byteOffset, zip.byteLength)
  const decoder = new TextDecoder()

  const eocdOffset = zip.byteLength - 22
  expect(view.getUint32(eocdOffset, true)).toBe(0x06054b50)
  const eocdCount = view.getUint16(eocdOffset + 8, true)
  const totalCount = view.getUint16(eocdOffset + 10, true)
  expect(eocdCount).toBe(totalCount)

  const cdSize = view.getUint32(eocdOffset + 12, true)
  const cdOffset = view.getUint32(eocdOffset + 16, true)
  expect(cdOffset + cdSize).toBe(eocdOffset)

  const entries: ParsedZipEntry[] = []
  let cdPos = cdOffset
  let centralCount = 0

  while (cdPos < eocdOffset) {
    expect(view.getUint32(cdPos, true)).toBe(0x02014b50)
    const flags = view.getUint16(cdPos + 8, true)
    const method = view.getUint16(cdPos + 10, true)
    const crc = view.getUint32(cdPos + 16, true)
    const compressedSize = view.getUint32(cdPos + 20, true)
    const uncompressedSize = view.getUint32(cdPos + 24, true)
    const nameLen = view.getUint16(cdPos + 28, true)
    const extraLen = view.getUint16(cdPos + 30, true)
    const commentLen = view.getUint16(cdPos + 32, true)
    const localOffset = view.getUint32(cdPos + 42, true)
    const cdName = decoder.decode(zip.subarray(cdPos + 46, cdPos + 46 + nameLen))

    expect(view.getUint32(localOffset, true)).toBe(0x04034b50)
    const localFlags = view.getUint16(localOffset + 6, true)
    const localMethod = view.getUint16(localOffset + 8, true)
    const localCrc = view.getUint32(localOffset + 14, true)
    const localSize = view.getUint32(localOffset + 22, true)
    const localNameLen = view.getUint16(localOffset + 26, true)
    const localExtraLen = view.getUint16(localOffset + 28, true)
    const localName = decoder.decode(zip.subarray(localOffset + 30, localOffset + 30 + localNameLen))

    expect(localName).toBe(cdName)
    expect(localFlags).toBe(flags)
    expect(localMethod).toBe(method)
    expect(localCrc).toBe(crc)
    expect(localSize).toBe(uncompressedSize)

    const dataStart = localOffset + 30 + localNameLen + localExtraLen
    const data = zip.slice(dataStart, dataStart + uncompressedSize)
    entries.push({
      name: cdName,
      flags,
      method,
      crc,
      compressedSize,
      uncompressedSize,
      data,
    })

    cdPos += 46 + nameLen + extraLen + commentLen
    centralCount++
  }

  return { entries, eocdCount, centralCount }
}

describe('buildZipArchive', () => {
  it('packs multiple files with valid headers, CRCs, and exact byte payloads', () => {
    const encoder = new TextEncoder()
    const payloadA = encoder.encode('solid test\nendsolid test\n')
    const payloadB = new Uint8Array([0, 1, 2, 3, 255, 128, 64])

    const zip = buildZipArchive([
      { name: 'holder-tray.stl', data: payloadA },
      { name: 'holder-hooks.stl', data: payloadB },
    ])

    const parsed = parseZipEntries(zip)
    expect(parsed.eocdCount).toBe(2)
    expect(parsed.centralCount).toBe(2)
    expect(parsed.entries.map(e => e.name)).toEqual(['holder-tray.stl', 'holder-hooks.stl'])
    expect(parsed.entries[0]?.crc).toBe(crc32(payloadA))
    expect(parsed.entries[0]?.data).toEqual(payloadA)
    expect(parsed.entries[1]?.crc).toBe(crc32(payloadB))
    expect(parsed.entries[1]?.data).toEqual(payloadB)
    expect(parsed.entries[0]?.method).toBe(0)
    expect(parsed.entries[0]?.flags).toBe(0x0800)
  })

  it('preserves UTF-8 / Cyrillic filenames and normalizes unsafe paths', () => {
    const data = new Uint8Array([42, 43])
    const zip = buildZipArchive([
      { name: '..\\папка/деталь 1.stl', data },
      { name: '///', data },
    ])

    const parsed = parseZipEntries(zip)
    expect(parsed.entries.map(e => e.name)).toEqual(['папка/деталь 1.stl', 'file'])
    expect(parsed.entries[0]?.flags).toBe(0x0800)
  })

  it('deduplicates colliding filenames cleanly before extension', () => {
    const a = new Uint8Array([1])
    const b = new Uint8Array([2])
    const c = new Uint8Array([3])
    const d = new Uint8Array([4])
    const e = new Uint8Array([5])

    const zip = buildZipArchive([
      { name: 'part.stl', data: a },
      { name: 'part.stl', data: b },
      { name: 'part.stl', data: c },
      { name: 'readme', data: d },
      { name: 'readme', data: e },
    ])

    const parsed = parseZipEntries(zip)
    expect(parsed.entries.map(item => item.name)).toEqual([
      'part.stl',
      'part_2.stl',
      'part_3.stl',
      'readme',
      'readme_2',
    ])
    expect(parsed.entries.map(item => item.data[0])).toEqual([1, 2, 3, 4, 5])
  })

  it('builds a valid empty archive when given zero entries', () => {
    const zip = buildZipArchive([])
    const parsed = parseZipEntries(zip)
    expect(parsed.eocdCount).toBe(0)
    expect(parsed.centralCount).toBe(0)
    expect(parsed.entries).toEqual([])
  })
})
