import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "../lib/api";

const SITE = "https://codaksh.com/";

/** Who ships NanoMind. The desktop app opens the site in the browser; the
 * design preview follows the link itself. */
export default function BuiltBy() {
  return (
    <p className="text-note text-ink-muted">
      NanoMind 0.1.0 beta. Built by{" "}
      <a
        href={SITE}
        className="text-ink-soft underline decoration-line underline-offset-2 hover:text-ink"
        onClick={(event) => {
          if (!isDesktop) return;
          event.preventDefault();
          void invoke("open_homepage");
        }}
      >
        Codaksh Dev
      </a>
      .
    </p>
  );
}
