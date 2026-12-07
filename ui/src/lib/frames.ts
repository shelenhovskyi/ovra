// Decoding for live screens (the simulator, the agent browser): a frame becomes an ImageBitmap the caller draws on a
// canvas and closes when the next one shows. Never a `data:` URL on an <img>: WebKit keeps every such URL's image in
// its memory cache, so a stream of them grew the window by hundreds of megabytes in a minute.

/** Decodes a base64 image off the main thread where the page can. */
export async function decodeFrame(base64: string, mime: string): Promise<ImageBitmap> {
  const text = atob(base64);
  const bytes = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
  return createImageBitmap(new Blob([bytes], { type: mime }));
}
