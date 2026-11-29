// Git-detected renames (git diff -M 876f0d7d5..d21e4d514) of paths bound by G0 v105, G1 v122
// or OwnRust86. The v106 re-freeze rebinds the moved bytes under the same binding ids.
import renames from './qualificationPathRenamesV106.json' with { type: 'json' }

export const PATH_RENAMES_SINCE_V105 = Object.freeze(renames)
