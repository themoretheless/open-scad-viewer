import { RUSH_GRAPH_INSTRUCTIONS } from './rushGraphInstructions'
import { createOpenScadMcpServer, type CreateOpenScadMcpServerOptions } from './createServer'
import { HeadlessGeometryService } from './geometryService'
<<<<<<< HEAD
import { registerRushGraphTools } from './rushGraphTools'
import { registerDirectTransactionTool } from './registerDirectTransactionTool'
=======
import { registerStatelessDomainTools } from './registerStatelessDomainTools'
import { hasProfile } from './toolsetProfiles'
>>>>>>> 1d1f6e012 (Implement full MCP coverage across CAD/CAM/CAE domains with toolset profiles and 100% matrix tests)

/** Extend the frozen MCP factory without changing its qualification evidence. */
export function createRushGraphMcpServer(options: CreateOpenScadMcpServerOptions) {
  const geometry = options.geometry ?? new HeadlessGeometryService()
<<<<<<< HEAD
  const server = createOpenScadMcpServer({
    ...options,
    geometry,
    additionalInstructions: [RUSH_GRAPH_INSTRUCTIONS, options.additionalInstructions].filter(Boolean).join('\n\n'),
  })
  registerRushGraphTools(server, geometry)
  registerDirectTransactionTool(server)
=======
  const includeRushInstructions = hasProfile(options.toolsetProfiles, 'rush')
  const server = createOpenScadMcpServer({
    ...options,
    geometry,
    additionalInstructions: [
      includeRushInstructions ? RUSH_GRAPH_INSTRUCTIONS : undefined,
      options.additionalInstructions,
    ]
      .filter(Boolean)
      .join('\n\n'),
  })
  registerStatelessDomainTools(server, geometry, options.toolsetProfiles)
>>>>>>> 1d1f6e012 (Implement full MCP coverage across CAD/CAM/CAE domains with toolset profiles and 100% matrix tests)
  return server
}
