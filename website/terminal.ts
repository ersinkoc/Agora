// Stream the fixture output into the existing terminal. Its input still uses the
// demo source's local echo, never a connection to a machine.
import { demoSource as echo } from "./source.ts?original";
let agents = [];
window.addEventListener("tour", (e: CustomEvent) => {
  if (e.detail.frame) agents = e.detail.frame.agents;
});
export function demoSource(banner: string) {
  const id = agents.find((a) => a.preview === banner)?.id;
  return {
    connect(onEvent) {
      const current = () => agents.find((a) => a.id === id)?.preview ?? banner;
      let previous = current();
      const session = echo(previous).connect(onEvent);
      const update = () => {
        const next = current();
        if (next === previous) return;
        previous = next;
        onEvent({
          type: "data",
          bytes: new TextEncoder().encode(
            "\x1b[2J\x1b[H" + next.replaceAll("\n", "\r\n") + "\r\n$ ",
          ),
        });
      };
      window.addEventListener("tour", update);
      return {
        ...session,
        close() {
          window.removeEventListener("tour", update);
          session.close();
        },
      };
    },
  };
}
