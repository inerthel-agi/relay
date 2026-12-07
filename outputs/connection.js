/* Shared connection plumbing for Relay browser outputs (OBS pages and widgets). */
const RelayConnection = {
  /** Secret from the page URL, or the meta tag that short OBS URLs carry. */
  secret(parameters) {
    return parameters.get("secret")
      || document.querySelector('meta[name="relay-secret"]')?.content
      || "";
  },

  legacySource(client) {
    if (client !== "obs" || window.top !== window) return "";
    const path = window.location.pathname;
    return ["/medias", "/audios", "/stickers", "/notifications", "/youtube"].includes(path) ? "&legacy=1" : "";
  },

  reconnect(connect, probeUrl, enabled = () => true) {
    let timer, pendingPort, probingPort;
    let delay = 1000;
    let unloading = false;
    let generation = 0;

    function cancel() {
      window.clearTimeout(timer);
      timer = undefined;
      probingPort = undefined;
      generation++;
    }

    function moveToPendingPort() {
      const attempt = generation;
      probingPort = pendingPort;
      RelayConnection.moveToPort(pendingPort, probeUrl, () => unloading || !enabled() || attempt !== generation);
    }

    return {
      setPort(configuredPort) {
        if (Number.isInteger(configuredPort) && configuredPort > 0 && configuredPort <= 65535) {
          pendingPort = String(configuredPort) !== window.location.port ? configuredPort : undefined;
        }
      },
      opened() { delay = 1000; },
      closed() {
        if (unloading || !enabled()) return;
        if (pendingPort) {
          if (probingPort === pendingPort) return;
          cancel();
          moveToPendingPort();
        } else if (timer === undefined) {
          timer = window.setTimeout(() => {
            timer = undefined;
            if (!unloading && enabled()) connect();
          }, delay);
          delay = Math.min(delay * 2, 10000);
        }
      },
      cancel,
      unload() { unloading = true; cancel(); },
    };
  },

  /**
   * Relay moved to another port. OBS Browser Sources never retry a failed page
   * load, so the new server is probed before navigating to it.
   */
  moveToPort(port, probeUrl, isUnloading = () => false, delay = 1000) {
    if (isUnloading()) return;
    // Inside a combined source, a frame that moved alone would be on another
    // origin than its parent, which `frame-ancestors 'self'` refuses: move the parent.
    let page = window;
    try {
      if (window.top && window.top !== window && window.top.location.host) page = window.top;
    } catch {
      // The parent is on another origin: only this frame can move.
    }
    const nextUrl = new URL(page.location.href);
    nextUrl.port = String(port);
    const probe = new WebSocket(probeUrl(`${window.location.hostname}:${port}`));
    let ready = false;
    const probeWatchdog = window.setTimeout(() => {
      if (!ready) probe.close();
    }, 5000);
    probe.addEventListener("open", () => {
      ready = true;
      window.clearTimeout(probeWatchdog);
      probe.close();
      if (!isUnloading()) page.location.replace(nextUrl.href);
    });
    probe.addEventListener("close", () => {
      window.clearTimeout(probeWatchdog);
      if (!ready && !isUnloading()) {
        // Same backoff as reconnect: a new port that never comes up is probed
        // less and less often, not every second for hours.
        window.setTimeout(
          () => RelayConnection.moveToPort(port, probeUrl, isUnloading, Math.min(delay * 2, 10000)),
          delay,
        );
      }
    });
  },

  /**
   * Sends this page's uncaught errors to Relay's log file (relay.log), at most
   * one every 10 s. `send` posts a message on the page's current socket.
   */
  reportErrors(send) {
    if (typeof window.addEventListener !== "function") return;
    let lastSent = 0;
    const report = (text) => {
      const now = Date.now();
      if (now - lastSent < 10000) return;
      lastSent = now;
      try {
        // An error text can quote a URL with the page secret in its query.
        send({ type: "clientError", payload: String(text).replace(/\b(secret|token)=[^&\s]+/gi, "$1=[redacted]").slice(0, 300) });
      } catch { /* No socket yet: the error is lost, the page keeps running. */ }
    };
    window.addEventListener("error", (event) => {
      let where = "";
      // The path only: the page URL can carry its secret in the query.
      try { where = event.filename ? ` (${new URL(event.filename).pathname}:${event.lineno})` : ""; } catch { /* Not a URL. */ }
      report(`${event.message || "error"}${where}`);
    });
    window.addEventListener("unhandledrejection", (event) => {
      report(`unhandled rejection: ${event.reason?.message || event.reason}`);
    });
  },

  /**
   * A page kept open across a Relay restart (often an update) reconnects with
   * its old code. The returned check reloads it when the Relay session changes.
   */
  reloadOnRestart() {
    let session;
    return (next) => {
      if (typeof next !== "string" || !next) return false;
      session ??= next;
      if (next === session) return false;
      window.location.reload();
      return true;
    };
  },
};
