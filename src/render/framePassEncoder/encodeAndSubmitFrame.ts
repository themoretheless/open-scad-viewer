// framePassEncoder: encodeAndSubmitFrame.
import { invert } from '../../kernel/geometry/math3d'

import type { ShadingModel } from '../rendererContracts'

import { resolveMeshShaderId } from '../rendererContracts'

import { isTransparentAlpha } from '../backendQuality'

import { SCENE_UNIFORM_LAYOUT } from '../shaders'

import { DEEP_DEPTH, TRANSPARENT_DEPTH, type PipelineFlavor } from '../pipelineFactory'

import { fillSceneUniforms } from '../uniformFill'

import { NO_GHOST_MESHES, type GMesh, type OverlaySlot } from '../types'

import { sortEdgeDraws, sortOpaqueDraws } from '../drawSorting'
import { instanceStepEligible } from '../instanceStepRuns'
import { EncodeFramePassContext, groupByShadingModel, setObjectStyleImmediate } from './groupByShadingModel'

/** Line-list overlay (position + RGBA) drawn with the selection overlay pipeline. */
function drawLineSlot(
  pass: GPURenderPassEncoder,
  pipeline: GPURenderPipeline,
  sceneBG: GPUBindGroup,
  slot: OverlaySlot,
) {
  if (!slot.buffer || !slot.count) return
  pass.setPipeline(pipeline)
  pass.setBindGroup(0, sceneBG)
  pass.setVertexBuffer(0, slot.buffer)
  pass.draw(slot.count)
}

export function encodeAndSubmitFrame(frame: EncodeFramePassContext): void {
  const { canvas, dev, ctx, fmt, depth, sceneUB, sceneBG, pipelines, textures, eye, viewProjection, meshes } = frame

  const getRenderPipeline = (id: string, flavor: PipelineFlavor = {}): GPURenderPipeline =>
    pipelines.getRenderPipeline(dev, id, flavor)
  const extraBindGroupForShader = (id: string): GPUBindGroup | undefined =>
    pipelines.extraBindGroupForShader(id, textures)
  const meshTransparentPipeline = (): GPURenderPipeline => {
    const flavor: PipelineFlavor = { blend: 'alpha', depth: TRANSPARENT_DEPTH }
    return pipelines.immediateObjectLayout
      ? getRenderPipeline('mesh', { variant: 'immediate', ...flavor })
      : getRenderPipeline('mesh', flavor)
  }
  const deepMeshPipeline = (): GPURenderPipeline =>
    pipelines.immediateObjectLayout
      ? getRenderPipeline('deepMesh', { variant: 'immediate' })
      : getRenderPipeline('deepMesh')
  const deepEdgePipeline = (): GPURenderPipeline =>
    pipelines.immediateObjectLayout
      ? getRenderPipeline('edge', { variant: 'immediate', depth: DEEP_DEPTH })
      : getRenderPipeline('edge', { depth: DEEP_DEPTH })

  // Hoisted once per frame; the morph set cannot change mid-render.
  const hasMorph = meshes.some(mesh => mesh.morph)
  const sd = frame.sceneUniformScratch
  // Shadow tail: light VP + (enabled, texel, bias, strength). Enabled 0 keeps
  // every sampling shader on the pixel-identical unshadowed path.
  const shadowActive =
    textures.shadowsEnabled &&
    !!frame.bounds &&
    !!textures.shadowTexture &&
    textures.shadowTexture !== textures.shadowDummyTexture
  fillSceneUniforms(sd, {
    viewProjection,
    inverseVP: invert(viewProjection),
    eye,
    sectionNormal: frame.sectionNormal,
    sectionOffset: frame.sectionOffset,
    sectionEnabled: frame.sectionEnabled,
    gridStep: frame.gridStep,
    gridExtent: frame.gridExtent,
    gridFadeDistance: frame.gridFadeDistance,
    theme: frame.theme,
    shadowActive,
    bounds: frame.bounds,
    viewport: [canvas.clientWidth || canvas.width, canvas.clientHeight || canvas.height],
  })
  let sceneChanged = !frame.lastSceneUniformsValid
  if (!sceneChanged) {
    for (let i = 0; i < sd.length; i++) {
      if (sd[i] !== frame.lastSceneUniforms[i]) {
        sceneChanged = true
        break
      }
    }
  }
  if (sceneChanged) {
    dev.queue.writeBuffer(sceneUB, 0, sd)
    frame.lastSceneUniforms.set(sd)
    frame.setLastSceneUniformsValid(true)
  }

  // Classify draws before encoding: the shadow depth pass runs ahead of the
  // main pass and draws the same opaque set.
  const transitioning = frame.geometryGhosts.length > 0 || hasMorph
  // Opt-in instancing: instance-step runs replace the storage-buffer
  // `MeshInstances` path in every pass; off keeps the old path untouched.
  const steps = frame.instancing === true ? (frame.instanceSteps ?? null) : null
  const useWboit = frame.transparencyMode === 'wboit'
  frame.viewFrustum.update(viewProjection)
  frame.opaqueDraws.length = frame.edgeDraws.length = frame.transparentDraws.length = 0
  if (!useWboit) frame.transparentSort.begin()
  for (let index = 0; index < meshes.length; index++) {
    const mesh = meshes[index]!
    if (mesh.displayBox) continue
    if (
      !frame.isMeshVisible(index) ||
      (!mesh.morph && !frame.viewFrustum.intersects(mesh.worldBounds.center, mesh.worldBounds.radius))
    )
      continue
    if (isTransparentAlpha(mesh.alpha)) {
      if (useWboit) frame.transparentDraws.push(mesh)
      else frame.transparentSort.add(index, mesh.worldBounds.center)
    } else frame.opaqueDraws.push(mesh)
    const highlighted = frame.usesObjectSelectionStyle(index) || frame.usesObjectHoverStyle(index)
    if (mesh.edgeIB && (frame.displayMode === 'edges' || highlighted)) frame.edgeDraws.push(mesh)
  }
  sortOpaqueDraws(frame.opaqueDraws)
  sortEdgeDraws(frame.edgeDraws)

  const enc = dev.createCommandEncoder()

  // Contact shadow: render opaque meshes' depth from the key light into the
  // shadow map before the main pass samples it (surfaces + grid floor).
  if (shadowActive) {
    const vpOffset = SCENE_UNIFORM_LAYOUT.lightVPFloatOffset
    let vpChanged = !frame.shadowMapVPValid
    if (!vpChanged) {
      for (let i = 0; i < 16; i++) {
        if (sd[vpOffset + i] !== frame.shadowMapVP[i]) {
          vpChanged = true
          break
        }
      }
    }
    const shadowStale =
      vpChanged || frame.shadowMapRenderedEpoch !== frame.shadowMapEpoch || hasMorph || frame.geometryFade !== null
    if (shadowStale) {
      const shadowPass = enc.beginRenderPass({
        colorAttachments: [],
        depthStencilAttachment: {
          view: textures.shadowTexture!.createView(),
          depthClearValue: 1,
          depthLoadOp: 'clear',
          depthStoreOp: 'store',
        },
      })
      // Instancing: non-morphing casters draw as instance-step runs grouped
      // by asset (depth is order-independent); morphing casters stay below.
      const shadowRuns = steps ? ([] as GMesh[]) : null
      if (steps) {
        for (let index = 0; index < meshes.length; index++) {
          const mesh = meshes[index]!
          if (!frame.isMeshVisible(index) || mesh.displayBox || isTransparentAlpha(mesh.alpha)) continue
          if (!mesh.morph && mesh.ic > 0) shadowRuns!.push(mesh)
        }
        steps.shadow.draw(
          shadowPass,
          dev,
          getRenderPipeline('meshShadow', { variant: 'instanceStep' }),
          sceneBG,
          shadowRuns!,
          { order: 'asset' },
        )
      }
      shadowPass.setPipeline(getRenderPipeline('meshShadow'))
      shadowPass.setBindGroup(0, sceneBG)
      for (let index = 0; index < meshes.length; index++) {
        const mesh = meshes[index]!
        if (!frame.isMeshVisible(index) || mesh.displayBox || isTransparentAlpha(mesh.alpha)) continue
        if (shadowRuns && !mesh.morph && mesh.ic > 0) continue
        shadowPass.setBindGroup(1, mesh.bg)
        shadowPass.setVertexBuffer(0, mesh.vb)
        shadowPass.setVertexBuffer(1, mesh.morphSlot!)
        shadowPass.setIndexBuffer(mesh.ib, 'uint32')
        shadowPass.drawIndexed(mesh.ic)
      }
      shadowPass.end()
      frame.setShadowMapRenderedEpoch(frame.shadowMapEpoch)
      frame.shadowMapVP.set(sd.subarray(vpOffset, vpOffset + 16))
      frame.setShadowMapVPValid(true)
    }
  }

  // GPU CSG Preview: evaluate Boolean terms on WebGPU hardware when active
  const isCsgActive = frame.csgPreviewTree !== null && frame.csgPreviewTree.terms.length > 0
  const swapchainView = ctx.getCurrentTexture().createView()
  const aa =
    !isCsgActive && frame.antiAliasingPass && frame.antiAliasingMode && frame.antiAliasingMode !== 'off'
      ? frame.antiAliasingPass.prepare(dev, fmt, canvas.width, canvas.height, frame.antiAliasingMode, swapchainView)
      : null
  const sc = aa ? aa.sampleCount : 1
  pipelines.setSampleCount(sc)
  if (isCsgActive) {
    const csgDepthView = frame.ensureCsgDepthStencil(dev, canvas.width, canvas.height)
    if (csgDepthView) {
      const csgRenderer = frame.getCsgRenderer()
      csgRenderer.renderCsg(dev, enc, swapchainView, csgDepthView, frame.csgPreviewTree!, {
        viewProjection,
        eyePosition: [eye[0], eye[1], eye[2]],
        lightDirection: [0.55, 0.75, 0.45],
      })
    }
  }

  const depthView = frame.depthView ?? depth.createView()
  const pass = enc.beginRenderPass({
    colorAttachments: [
      {
        view: aa ? aa.colorView : swapchainView,
        ...(aa?.resolveTarget ? { resolveTarget: aa.resolveTarget } : {}),
        clearValue: {
          r: frame.backgroundColor[0],
          g: frame.backgroundColor[1],
          b: frame.backgroundColor[2],
          a: 1,
        },
        loadOp: isCsgActive ? 'load' : 'clear',
        storeOp: sc > 1 ? 'discard' : 'store',
      },
    ],
    depthStencilAttachment: {
      view: depthView,
      depthClearValue: 1,
      depthLoadOp: 'clear',
      depthStoreOp: 'store',
    },
  })

  if (frame.gridVisible && frame.gridQuadVB) {
    pass.setPipeline(getRenderPipeline('grid'))
    pass.setBindGroup(0, sceneBG)
    if (textures.shadowBG) pass.setBindGroup(1, textures.shadowBG)
    pass.setVertexBuffer(0, frame.gridQuadVB)
    pass.draw(6)
  }
  if (frame.gridVisible && frame.gridVB) {
    pass.setPipeline(getRenderPipeline('line'))
    pass.setBindGroup(0, sceneBG)
    pass.setVertexBuffer(0, frame.gridVB)
    pass.draw(frame.gridVC)
  }
  if (frame.measurementVB && frame.measurementVC) {
    pass.setPipeline(getRenderPipeline('line'))
    pass.setBindGroup(0, sceneBG)
    pass.setVertexBuffer(0, frame.measurementVB)
    pass.draw(frame.measurementVC)
  }

  if (!isCsgActive) {
    const customOpaque = frame.opaqueDraws.some(mesh => mesh.shadingModel !== 'phong')
    let meshIndex: Map<GMesh, number> | null = null
    const indexOf = (mesh: GMesh) =>
      (meshIndex ??= new Map(meshes.map((entry, index) => [entry, index]))).get(mesh) ?? -1
    // Shared assets draw as instance-step batches; morph/LOD/material entities
    // stay per-entity (`perEntity`) and go through the bundle below.
    const instanced =
      frame.instancing === true &&
      !customOpaque &&
      !transitioning &&
      frame.instancedOpaque.prepare(dev, frame.opaqueDraws, indexOf)
    if (!instanced) frame.instancedOpaque.reset()
    if (instanced) {
      const shadowBG = textures.shadowBG ?? undefined
      frame.instancedOpaque.encode(pass, getRenderPipeline('mesh', { variant: 'instanceStep' }), sceneBG, shadowBG)
      const rest = frame.instancedOpaque.perEntity as GMesh[]
      if (rest.length)
        frame.opaqueBundle.draw(pass, dev, fmt, getRenderPipeline('mesh'), sceneBG, rest, false, shadowBG, sc)
    } else if (
      !customOpaque &&
      (transitioning ||
        steps ||
        !frame.opaqueInstances.draw(
          pass,
          dev,
          pipelines.instanceBGL,
          getRenderPipeline('mesh', { variant: 'instanced' }),
          sceneBG,
          frame.opaqueDraws,
          false,
          textures.shadowBG ?? undefined,
        ))
    ) {
      frame.opaqueBundle.draw(
        pass,
        dev,
        fmt,
        getRenderPipeline('mesh'),
        sceneBG,
        frame.opaqueDraws,
        false,
        textures.shadowBG ?? undefined,
        sc,
      )
    } else if (customOpaque) {
      for (const group of groupByShadingModel(frame.opaqueDraws)) {
        const shaderId = resolveMeshShaderId(group[0]!.shadingModel)
        frame.opaqueBundle.draw(
          pass,
          dev,
          fmt,
          getRenderPipeline(shaderId),
          sceneBG,
          group,
          false,
          extraBindGroupForShader(shaderId),
          sc,
        )
      }
    }

    if (frame.sectionEnabled && frame.displayMode !== 'xray' && frame.opaqueDraws.length) {
      if (steps && !transitioning && frame.opaqueDraws.every(mesh => instanceStepEligible(mesh))) {
        steps.sectionCap.draw(
          pass,
          dev,
          getRenderPipeline('meshSectionCap', { variant: 'instanceStep' }),
          sceneBG,
          frame.opaqueDraws,
          { order: 'asset' },
        )
      } else
        frame.sectionCapBundle.draw(
          pass,
          dev,
          fmt,
          getRenderPipeline('meshSectionCap'),
          sceneBG,
          frame.opaqueDraws,
          false,
          extraBindGroupForShader('meshSectionCap'),
          sc,
        )
    }

    if (!useWboit) {
      pass.setPipeline(meshTransparentPipeline())
      pass.setBindGroup(0, sceneBG)
      if (textures.shadowBG) pass.setBindGroup(2, textures.shadowBG)
      const ghostMeshes = frame.geometryGhosts.length
        ? frame.geometryGhosts.flatMap(ghost => ghost.meshes).filter(mesh => mesh.alpha > 0)
        : NO_GHOST_MESHES
      ghostMeshes.forEach((mesh, index) => frame.transparentSort.add(meshes.length + index, mesh.worldBounds.center))
      const transparentOrder = frame.transparentSort.sort(eye, frame.tx, frame.ty, frame.tz)
      frame.transparentDraws.length = 0
      for (const { index } of transparentOrder)
        frame.transparentDraws.push(index < meshes.length ? meshes[index]! : ghostMeshes[index - meshes.length]!)
      const customTransparent = frame.transparentDraws.some(mesh => mesh.shadingModel !== 'phong')
      const transparentSteps =
        steps &&
        !customTransparent &&
        !transitioning &&
        frame.transparentDraws.length > 0 &&
        frame.transparentDraws.every(mesh => instanceStepEligible(mesh))
      if (transparentSteps) {
        steps.transparent.draw(
          pass,
          dev,
          getRenderPipeline('mesh', { variant: 'instanceStep', blend: 'alpha', depth: TRANSPARENT_DEPTH }),
          sceneBG,
          frame.transparentDraws,
          {
            order: 'consecutive',
            group1: textures.shadowBG ?? undefined,
          },
        )
      } else if (
        !customTransparent &&
        (transitioning ||
          steps ||
          !frame.transparentInstances.draw(
            pass,
            dev,
            pipelines.instanceBGL,
            getRenderPipeline('mesh', { variant: 'instanced', blend: 'alpha', depth: TRANSPARENT_DEPTH }),
            sceneBG,
            frame.transparentDraws,
            false,
            textures.shadowBG ?? undefined,
          ))
      ) {
        for (const g of frame.transparentDraws) {
          pass.setBindGroup(1, g.bg)
          setObjectStyleImmediate(pass, g, pipelines.immediateObjectStyle, frame.styleScratch)
          pass.setVertexBuffer(0, g.vb)
          pass.setVertexBuffer(1, g.morphSlot!)
          pass.setIndexBuffer(g.ib, 'uint32')
          pass.drawIndexed(g.ic)
        }
      } else if (customTransparent) {
        let activeModel: ShadingModel | null = null
        for (const g of frame.transparentDraws) {
          if (g.shadingModel !== activeModel) {
            activeModel = g.shadingModel
            const shaderId = resolveMeshShaderId(activeModel)
            pass.setPipeline(
              activeModel === 'phong'
                ? meshTransparentPipeline()
                : getRenderPipeline(shaderId, { blend: 'alpha', depth: TRANSPARENT_DEPTH }),
            )
            const extraGroup = extraBindGroupForShader(shaderId)
            if (extraGroup) pass.setBindGroup(2, extraGroup)
          }
          pass.setBindGroup(1, g.bg)
          if (activeModel === 'phong')
            setObjectStyleImmediate(pass, g, pipelines.immediateObjectStyle, frame.styleScratch)
          pass.setVertexBuffer(0, g.vb)
          pass.setVertexBuffer(1, g.morphSlot!)
          pass.setIndexBuffer(g.ib, 'uint32')
          pass.drawIndexed(g.ic)
        }
      }
    }
  }

  const deepSelectedIndex =
    frame.selectionMode === 'object' && (frame.selectedHit?.cycleIndex ?? 0) > 0 ? frame.selected : null
  if (deepSelectedIndex !== null) {
    const selectedMesh = meshes[deepSelectedIndex]
    if (frame.isMeshVisible(deepSelectedIndex) && selectedMesh) {
      pass.setPipeline(deepMeshPipeline())
      pass.setBindGroup(0, sceneBG)
      pass.setBindGroup(1, selectedMesh.bg)
      const deepGroup = extraBindGroupForShader('deepMesh')
      if (deepGroup) pass.setBindGroup(2, deepGroup)
      setObjectStyleImmediate(pass, selectedMesh, pipelines.immediateObjectStyle, frame.styleScratch)
      pass.setVertexBuffer(0, selectedMesh.vb)
      pass.setVertexBuffer(1, selectedMesh.morphSlot!)
      pass.setIndexBuffer(selectedMesh.ib, 'uint32')
      pass.drawIndexed(selectedMesh.ic)
    }
  }

  if (
    !frame.geometryFade &&
    !frame.geometryGhosts.length &&
    !hasMorph &&
    frame.sourceFaceSlot.buffer &&
    frame.sourceFaceSlot.count
  ) {
    pass.setPipeline(getRenderPipeline('selectionOverlay'))
    pass.setBindGroup(0, sceneBG)
    pass.setVertexBuffer(0, frame.sourceFaceSlot.buffer)
    pass.draw(frame.sourceFaceSlot.count)
  }

  if (
    !frame.geometryFade &&
    !frame.geometryGhosts.length &&
    !hasMorph &&
    frame.selectionFaceSlot.buffer &&
    frame.selectionFaceSlot.count
  ) {
    pass.setPipeline(getRenderPipeline('selectionOverlay'))
    pass.setBindGroup(0, sceneBG)
    pass.setVertexBuffer(0, frame.selectionFaceSlot.buffer)
    pass.draw(frame.selectionFaceSlot.count)
  }

  const edgeGroup = extraBindGroupForShader('edge')
  if (steps && !transitioning) {
    steps.edges.draw(pass, dev, getRenderPipeline('edge', { variant: 'instanceStep' }), sceneBG, frame.edgeDraws, {
      edges: true,
      order: 'asset',
    })
  } else if (
    transitioning ||
    steps ||
    !frame.edgeInstances.draw(
      pass,
      dev,
      pipelines.instanceBGL,
      getRenderPipeline('edge', { variant: 'instanced' }),
      sceneBG,
      frame.edgeDraws,
      true,
      edgeGroup,
    )
  ) {
    frame.edgeBundle.draw(pass, dev, fmt, getRenderPipeline('edge'), sceneBG, frame.edgeDraws, true, edgeGroup, sc)
  }

  if (deepSelectedIndex !== null) {
    const selectedMesh = meshes[deepSelectedIndex]
    if (frame.isMeshVisible(deepSelectedIndex) && selectedMesh?.edgeIB) {
      pass.setPipeline(deepEdgePipeline())
      pass.setBindGroup(0, sceneBG)
      pass.setBindGroup(1, selectedMesh.bg)
      const deepGroup = extraBindGroupForShader('edge')
      if (deepGroup) pass.setBindGroup(2, deepGroup)
      setObjectStyleImmediate(pass, selectedMesh, pipelines.immediateObjectStyle, frame.styleScratch)
      pass.setVertexBuffer(0, selectedMesh.vb)
      pass.setVertexBuffer(1, selectedMesh.morphSlot!)
      pass.setIndexBuffer(selectedMesh.edgeIB, 'uint32')
      pass.drawIndexed(selectedMesh.edgeIC)
    }
  }

  const overlaysStable = !frame.geometryFade && !frame.geometryGhosts.length && !hasMorph
  const lineList = getRenderPipeline('selectionOverlay', { topology: 'line-list' })
  drawLineSlot(pass, lineList, sceneBG, frame.boundingBoxSlot)
  if (overlaysStable) drawLineSlot(pass, lineList, sceneBG, frame.sourceLineSlot)
  if (overlaysStable) drawLineSlot(pass, lineList, sceneBG, frame.selectionLineSlot)
  if (overlaysStable) frame.parts?.draw(pass, sceneBG, getRenderPipeline)
  if (overlaysStable && frame.deepSelectionLineSlot.buffer && frame.deepSelectionLineSlot.count) {
    drawLineSlot(
      pass,
      getRenderPipeline('selectionOverlay', { topology: 'line-list', depth: DEEP_DEPTH }),
      sceneBG,
      frame.deepSelectionLineSlot,
    )
  }

  pass.end()

  // WBOIT runs after the main opaque render pass ends so the command encoder
  // never has two concurrent render passes open and depthView has full opaque depth.
  if (!isCsgActive && useWboit) {
    for (const ghost of frame.geometryGhosts) {
      for (const gMesh of ghost.meshes) {
        if (gMesh.alpha > 0) frame.transparentDraws.push(gMesh)
      }
    }
    if (frame.transparentDraws.length) {
      sortOpaqueDraws(frame.transparentDraws)
      const wboit = frame.getWboitRenderer()
      wboit.ensureTextures(dev, canvas.width, canvas.height, sc)
      const wboitPass = wboit.beginWboitPass(enc, depthView)
      wboitPass.setBindGroup(0, sceneBG)
      if (textures.shadowBG) wboitPass.setBindGroup(2, textures.shadowBG)

      let activeModel: ShadingModel | null = null
      for (const g of frame.transparentDraws) {
        if (g.shadingModel !== activeModel) {
          activeModel = g.shadingModel
          const shaderId = resolveMeshShaderId(activeModel)
          const pipe = wboit.getWboitPipeline(dev, shaderId, pipelines.objectLayout, pipelines.vertexLayouts.mesh, sc)
          wboitPass.setPipeline(pipe)
          const extraGroup = extraBindGroupForShader(shaderId)
          if (extraGroup) wboitPass.setBindGroup(2, extraGroup)
        }
        wboitPass.setBindGroup(1, g.bg)
        wboitPass.setVertexBuffer(0, g.vb)
        wboitPass.setVertexBuffer(1, g.morphSlot!)
        wboitPass.setIndexBuffer(g.ib, 'uint32')
        wboitPass.drawIndexed(g.ic)
      }
      wboitPass.end()

      wboit.composite(dev, enc, aa ? aa.singleSampleView : swapchainView, fmt)
    }
  }

  if (aa?.fxaa && frame.antiAliasingPass) {
    frame.antiAliasingPass.encodeFxaa(enc, swapchainView)
  }

  dev.queue.submit([enc.finish()])
}
