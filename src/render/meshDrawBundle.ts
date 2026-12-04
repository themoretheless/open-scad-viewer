/** Native command reuse; buffer contents (camera, clipping, styles) stay live. */
export interface BundleMesh {
  vb: GPUBuffer
  ib: GPUBuffer
  ic: number
  bg: GPUBindGroup
  edgeIB: GPUBuffer | null
  edgeIC: number
  /**
   * Vertex slot 1 binding: the morph source positions while the mesh morphs,
   * otherwise the shared zero buffer. A start or finish of a morph changes
   * this identity and forces a bundle rebuild.
   */
  morphSlot: GPUBuffer | null
}

export class MeshDrawBundle {
  private bundle: GPURenderBundle | null = null
  private meshes: BundleMesh[] = []
  private indices: Array<GPUBuffer | null> = []
  private morphSlots: Array<GPUBuffer | null> = []
  private counts: number[] = []
  private pipeline: GPURenderPipeline | null = null
  private scene: GPUBindGroup | null = null
  /** Extra group (e.g. the matcap capture) bound at index 2, part of the key. */
  private extraGroup: GPUBindGroup | null = null
  private sampleCount = 1

  clear() {
    this.bundle = null
    this.meshes.length = this.indices.length = this.morphSlots.length = this.counts.length = 0
    this.pipeline = null
    this.scene = null
    this.extraGroup = null
    this.sampleCount = 1
  }

  draw(
    pass: GPURenderPassEncoder,
    device: GPUDevice,
    format: GPUTextureFormat,
    pipeline: GPURenderPipeline,
    scene: GPUBindGroup,
    meshes: readonly BundleMesh[],
    edges = false,
    extraGroup?: GPUBindGroup,
    sampleCount = 1,
  ) {
    const encode = (encoder: GPURenderPassEncoder | GPURenderBundleEncoder) => {
      encoder.setPipeline(pipeline)
      encoder.setBindGroup(0, scene)
      if (extraGroup) encoder.setBindGroup(2, extraGroup)
      for (const mesh of meshes) {
        encoder.setBindGroup(1, mesh.bg)
        encoder.setVertexBuffer(0, mesh.vb)
        encoder.setVertexBuffer(1, mesh.morphSlot!)
        encoder.setIndexBuffer(edges ? mesh.edgeIB! : mesh.ib, 'uint32')
        encoder.drawIndexed(edges ? mesh.edgeIC : mesh.ic)
      }
    }
    // Small lists cost less to encode directly; do not retain an old large scene.
    if (meshes.length < 16) {
      this.clear()
      if (meshes.length) encode(pass)
      return
    }
    let changed =
      !this.bundle ||
      this.pipeline !== pipeline ||
      this.scene !== scene ||
      this.extraGroup !== (extraGroup ?? null) ||
      this.sampleCount !== sampleCount ||
      this.meshes.length !== meshes.length
    for (let i = 0; !changed && i < meshes.length; i++) {
      const mesh = meshes[i]!
      changed =
        this.meshes[i] !== mesh ||
        this.indices[i] !== (edges ? mesh.edgeIB : mesh.ib) ||
        this.morphSlots[i] !== mesh.morphSlot ||
        this.counts[i] !== (edges ? mesh.edgeIC : mesh.ic)
    }
    if (changed) {
      const encoder = device.createRenderBundleEncoder({
        colorFormats: [format],
        depthStencilFormat: 'depth24plus',
        ...(sampleCount > 1 ? { sampleCount } : {}),
      })
      encode(encoder)
      const bundle = encoder.finish()
      this.meshes.length = this.indices.length = this.morphSlots.length = this.counts.length = meshes.length
      for (let i = 0; i < meshes.length; i++) {
        const mesh = meshes[i]!
        this.meshes[i] = mesh
        this.indices[i] = edges ? mesh.edgeIB : mesh.ib
        this.morphSlots[i] = mesh.morphSlot
        this.counts[i] = edges ? mesh.edgeIC : mesh.ic
      }
      this.pipeline = pipeline
      this.scene = scene
      this.extraGroup = extraGroup ?? null
      this.sampleCount = sampleCount
      this.bundle = bundle
    }
    pass.executeBundles([this.bundle!])
  }
}
