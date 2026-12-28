import { useLayoutEffect, useRef, useState } from 'react'
import { createLayoutObserver } from '../../../shared/layout-observer'

/** Match the virtual window to the scroll position the WebView actually accepted before paint. */
export function useGitFileViewport(
  count: number,
  rowHeight: number,
  overscan: number,
  initialScrollTop: number,
  resetKey: string,
) {
  const container = useRef<HTMLDivElement>(null)
  const restored = useRef<string | null>(null)
  const [viewport, setViewport] = useState({ top: 0, height: 240 })
  useLayoutEffect(() => {
    const node = container.current
    if (!node) return
    if (count && restored.current !== resetKey) {
      restored.current = resetKey
      node.scrollTop = initialScrollTop
    }
    const measure = () => {
      const { scrollTop: top, clientHeight: height } = node
      setViewport((current) =>
        current.top === top && current.height === height ? current : { top, height },
      )
    }
    measure()
    const observer = createLayoutObserver(measure)
    observer.observe(node)
    return () => observer.disconnect()
  }, [count, resetKey, initialScrollTop])
  const onScroll = (top: number) => {
    setViewport((current) =>
      Math.floor(current.top / rowHeight) === Math.floor(top / rowHeight)
        ? current
        : { ...current, top },
    )
  }
  const start = Math.max(0, Math.floor(viewport.top / rowHeight) - overscan)
  const end = Math.min(count, Math.ceil((viewport.top + viewport.height) / rowHeight) + overscan)
  return { container, onScroll, start, end }
}
