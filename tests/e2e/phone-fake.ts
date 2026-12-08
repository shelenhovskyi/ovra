import type { Page } from "@playwright/test";

/**
 * Answers `remote.*` for this page alone and passes every other frame to
 * the daemon: phone access is Ovra-wide, so turning it on in the shared
 * daemon would show in the other tests' windows.
 */
export async function fakePhoneAccess(page: Page, { enabled = false } = {}): Promise<(event: unknown) => void> {
  const off = { enabled: false, addresses: ["192.168.1.20"], connected: 0 };
  const on = { ...off, enabled: true, url: "https://192.168.1.20:52044" };
  let status: typeof off | typeof on = enabled ? on : off;
  let send: (event: unknown) => void = () => {
    throw new Error("no WebSocket yet");
  };
  await page.routeWebSocket(/\/ws/, (ws) => {
    send = (event) => ws.send(JSON.stringify({ event }));
    const server = ws.connectToServer();
    ws.onMessage((message) => {
      const frame = JSON.parse(String(message)) as { id: number; method: string };
      if (!frame.method?.startsWith("remote.")) {
        server.send(message);
        return;
      }
      const reply = (result: unknown) => ws.send(JSON.stringify({ id: frame.id, result }));
      const changed = () => ws.send(JSON.stringify({ event: { type: "remote.changed", data: status } }));
      switch (frame.method) {
        case "remote.enable":
          status = on;
          changed();
          return reply({ type: "remote.status", data: status });
        case "remote.disable":
          status = off;
          changed();
          return reply({ type: "remote.status", data: status });
        case "remote.status":
          return reply({ type: "remote.status", data: status });
        case "remote.devices":
          return reply({ type: "remote.devices", data: [] });
        case "remote.start_pairing":
          return reply({
            type: "remote.pairing",
            data: {
              url: `${on.url}/#pair=secret`,
              qr_svg: '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>',
              certificate_url: "http://192.168.1.20:52044/phone",
              certificate_qr_svg: '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>',
              certificate_fingerprint: "AB12 CD34",
              expires_in: 300,
            },
          });
        default:
          return reply({ type: "ok" });
      }
    });
  });
  return (event) => send(event);
}
