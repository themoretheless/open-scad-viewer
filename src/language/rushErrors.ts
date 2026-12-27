import { AbortedError } from './openscadErrors'

/** `text`: the program does not read or compile. `geometry`: it does, and its geometry cannot be built or fails its own checks. */
export type RushProgramStage = 'text' | 'geometry'

/** Why a Rush program gives no model, in words for its author. */
export class RushProgramError extends Error {
  constructor(
    readonly stage: RushProgramStage,
    message: string,
    /** Line of the program, when it is known. */
    readonly line: number | null = null,
    cause?: unknown,
  ) {
    super(message, cause === undefined ? undefined : { cause })
    this.name = 'RushProgramError'
  }
}

/** The words about a statement start with its line. */
const PLACE = /^Rush line (\d{1,7})[:,] /

export function rushTextError(message: string): RushProgramError {
  const line = PLACE.exec(message)
  return new RushProgramError('text', message, line ? Number(line[1]) : null)
}

const FAULTS = [
  TypeError,
  ReferenceError,
  WebAssembly.RuntimeError,
  WebAssembly.CompileError,
  WebAssembly.LinkError,
] as const

/** Something broke on the way, as opposed to a model that was refused. */
function isFault(error: unknown): boolean {
  for (let at = error; at instanceof Error; at = at.cause) if (FAULTS.some(fault => at instanceof fault)) return true
  return false
}

/** The words of an error for the author of the program, and the line they are about. */
export interface RushErrorWords {
  readonly message: string
  readonly line: number | null
}

/**
 * What stopped a Rush program, as its author should read it: `words` finds the place in the program.
 * Cancelling and faults of the application pass as they are.
 */
export function rushProgramFailure(
  stage: RushProgramStage,
  error: unknown,
  words: (error: Error) => RushErrorWords = ({ message }) => ({ message, line: null }),
): unknown {
  if (error instanceof DOMException && error.name === 'AbortError') return new AbortedError()
  if (!(error instanceof Error) || error instanceof RushProgramError || error instanceof AbortedError || isFault(error))
    return error
  const { message, line } = words(error)
  return new RushProgramError(
    stage,
    line === null || PLACE.test(message) ? message : `Rush line ${line}: ${message}`,
    line,
    error,
  )
}
