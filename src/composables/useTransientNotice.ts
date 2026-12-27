import { onUnmounted, type Ref } from 'svet'
export function useTransientNotice(notice: Ref<string>, duration = 2200) {
  let timer: ReturnType<typeof setTimeout> | null = null
  onUnmounted(() => {
    if (timer) clearTimeout(timer)
  })
  return (message: string, shown = duration) => {
    notice.value = message
    if (timer) clearTimeout(timer)
    timer = setTimeout(() => {
      notice.value = ''
    }, shown)
  }
}
