import type { MainSolidJob, MainSolidResults } from '../kernel/mainSolidProtocol'

type SurfaceMatchArgs = Extract<MainSolidJob, { kind: 'surfaceMatch' }>['args']
type SeamPrepareArgs = Extract<MainSolidJob, { kind: 'seamPrepare' }>['args']

export interface SolidKernelModule {
  connectedEdgeChain(edges: string, seeds: string): string
  partialAnnularPreview(input: string, edge: number, radius: number): string
  planarBodyEdit(input: string, options: string): string
  solidBodyEdges(input: string): string
  surfaceEdit(prepare: boolean, input: string, reference: string, edited: string, options: string): string
  skadisVoronoiDefaultsJson(): string
  legacyBoxDefaultsJson(): string
  skadisVoronoiPresetsJson(): string
  parseSkadisVoronoiBoxJson(input: string): string
  parseLegacyBoxJson(input: string): string
  computeSkadisLayoutJson(input: string): string
  summarizeSkadisBox(input: string, locale: string): string
  generateSkadisVoronoiBox(input: string, locale: string): string
  generateLegacyBox(input: string): string
  generateBushing(input: string): string
  computeBushingSuggestionsJson(changedKey: string, input: string): string
  standardMetricPitch(diameter: number): number
  fdmRadialClearance(diameter: number): number
  generateSpinner(input: string): string
  generateSpinnerSafe(input: string): string
  computeSpinnerSuggestionsJson(changedName: string, input: string): string
  createMechanicalDocumentJson(input: string): string
}

export function getSolidKernelSync(): SolidKernelModule
export function loadSolidActions(): Promise<SolidKernelModule>
export function connectedEdgeChain(
  edges: ReadonlyArray<{ a: unknown; b: unknown }>,
  seeds: readonly number[],
): Promise<number[]>
export function editSolidSurfaces(prepare: false, ...args: SurfaceMatchArgs): Promise<MainSolidResults['surfaceMatch']>
export function editSolidSurfaces(prepare: true, ...args: SeamPrepareArgs): Promise<MainSolidResults['seamPrepare']>
