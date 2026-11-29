import { isDirectEntry } from '../codeModeCliMain'
import { runOsvCli } from './cliMain'

export { generateOpenCliSpec, OPENCLI_SPEC_VERSION } from './openCliSpec'
export { osvHelpText, parseOsvCliArgs, type OsvCliCommand } from './cliParser'
export { runOsvCli } from './cliMain'

if (isDirectEntry(import.meta.url)) {
  void runOsvCli()
}
