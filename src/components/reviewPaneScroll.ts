/** Scrolls the `.pane-body` inside the review pane identified by `paneId`. */
export function scrollReviewPaneBody(paneId: string, to: "top" | "bottom" | number): void {
  const body = document.querySelector<HTMLElement>(`[data-pane-id="${paneId}"] .pane-body`);
  if (!body) return;
  if (typeof to === "number") body.scrollBy?.({ top: to });
  else body.scrollTo?.({ top: to === "top" ? 0 : body.scrollHeight });
}
