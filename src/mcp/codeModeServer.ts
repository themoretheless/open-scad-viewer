#!/usr/bin/env node
import type { CodeModeCliCommand } from './codeModeCliMain'
import { ensureRawSourceLoader } from './ensureRawSourceLoader'
ensureRawSourceLoader()
const cliModule = await import('./codeModeCliMain.ts')
export const parseCodeModeCliArgs = cliModule.parseCodeModeCliArgs
export const runCodeModeStdioServer = cliModule.runCodeModeStdioServer
export type { CodeModeCliCommand }
if (cliModule.isDirectEntry(import.meta.url)) void cliModule.main()
