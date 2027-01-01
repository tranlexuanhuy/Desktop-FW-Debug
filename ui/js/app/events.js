"use strict";
// Live events from the server, routed to the views.

function connectEvents() {
  const source = new EventSource("/api/events?token=" + encodeURIComponent(TOKEN));
  source.onmessage = (message) => {
    const event = JSON.parse(message.data);
    if (event.kind === "hello") {
      // The server replays its history, so start clean to avoid duplicates.
      views.forEach((v) => { v.log.replaceChildren(); v.plot?.clear(); v.power?.clear(); });
      $("#f-log").replaceChildren();
      $("#j-log").replaceChildren();
      $("#m-log").replaceChildren();
      $("#o-log").replaceChildren();
      return;
    }
    if (event.channel === "ssh" || event.channel.startsWith("linux")) return linuxEvent(event);
    if (event.channel === "flash") return flashEvent(event);
    if (event.channel === "project") return projectEvent(event);
    if (event.channel === "production" || event.channel === "ota") return toolEvent(event);
    if (event.kind === "done") return;
    views.forEach((view, pane) => {
      if (channelOf(pane) !== event.channel) return;
      view.add(event);
      if (event.kind === "status" && view.setOpen) {
        if (/^(Opened|Reconnected)/.test(event.text)) view.setOpen(true);
        if (/^Closed/.test(event.text)) view.setOpen(false);
      }
    });
  };
}
