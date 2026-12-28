import type { DirectDocument } from '../../app/directModeling'
import type { BlenderRefusal } from '../../kernel/blenderReturn'
import type { SolidSceneEditOptions } from '../../kernel/solidSceneEdit'

export interface TakeFromBlender {
  document: () => DirectDocument
  label: (ru: string, en: string) => string
  edit: (options: SolidSceneEditOptions) => Promise<DirectDocument>
  commit: (build: () => Promise<DirectDocument>, after: () => void) => Promise<boolean>
  done: (message: string) => void
}

/** Applies a file sent back from Blender as one step of the history. */
export async function takeFromBlender(text: string, options: TakeFromBlender): Promise<void> {
  const { label } = options
  const { planBlenderReturn } = await import('../../kernel/blenderReturn')
  const { refused, ...returned } = planBlenderReturn(options.document(), text)
  const reasons: Record<BlenderRefusal['reason'], string> = {
    missing: label('тела больше нет', 'the body is gone'),
    changed: label('тело изменилось после отправки', 'the body has changed since it was sent'),
    array: label('тело входит в живой массив', 'the body belongs to a live array'),
    exact: label('сетка не может заменить точное тело', 'a mesh cannot replace an exact body'),
  }
  const left = refused.map(item => `«${item.name}»: ${reasons[item.reason]}`).join('; ')
  const count = returned.moves.length + returned.meshes.length
  if (!count) throw Error(label('Из файла ничего не принято. ', 'Nothing was taken from the file. ') + left)
  const edit: SolidSceneEditOptions = {
    operation: 'blender-return',
    returned,
    id: '',
    ids: [],
    createdId: '',
    x: 0,
    y: 0,
    z: 0,
    axis: 'z',
    angle: 0,
    scale: 1,
  }
  await options.commit(
    () => options.edit(edit),
    () =>
      options.done(
        label('Из Blender: перемещено тел ', 'From Blender: bodies moved ') +
          returned.moves.length +
          label(', сеток ', ', meshes ') +
          returned.meshes.length +
          (left ? label('. Не принято: ', '. Not taken: ') + left : '') +
          '.',
      ),
  )
}
