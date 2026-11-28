#!/usr/bin/env node
import { ensureRawSourceLoader } from './ensureRawSourceLoader'
import type { McpCliOptions, RunMcpServerDependencies } from './serverMain'
ensureRawSourceLoader()
const serverModule = await import('./serverMain.ts')
export const parseMcpCliOptions = serverModule.parseMcpCliOptions
export const runMcpServer = serverModule.runMcpServer
export type { McpCliOptions, RunMcpServerDependencies }
if (serverModule.isDirectEntry(import.meta.url)) void serverModule.main()
