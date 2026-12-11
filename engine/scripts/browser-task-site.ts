// Two loopback sites for check-browser-tasks.ts. They copy the page patterns
// that broke agents on real sites: a link to another site, results that load
// after a slow fetch, a confirm() dialog, a form inside a frame, an ARIA
// combobox, a hover menu, a link that opens a new tab, a long list, a
// shadow-DOM control, a third-party frame added after load, a link that
// goes through another site's redirect, a form with filled secrets, a focus
// check, an autocomplete with a number field, a mailto: link, a page that saves
// late, and one with downloads and a file input. Port numbers differ, so the two sites are different
// origins.

const page = (title: string, body: string) => new Response(`<!doctype html>
<meta charset="utf-8"><title>${title}</title>
<style>body{font:15px system-ui;margin:24px} .menu{display:none} .host:hover .menu{display:block}</style>
${body}`, { headers: { "content-type": "text/html; charset=utf-8" } });

const attachment = (name: string, type: string) => new Response("a report the agent asked for", {
  headers: { "content-type": type, "content-disposition": `attachment; filename="${name}"` },
});

const products = ["Blue mug", "Red mug", "Travel mug", "Mug warmer"];

function home(other: number, url: URL) {
  const bounce = `http://127.0.0.1:${other}/bounce?to=${encodeURIComponent(url.origin + "/pricing")}`;
  return page("Task fixture", `<main><h1>Task fixture</h1>
    <a href="http://127.0.0.1:${other}/docs">Partner docs</a>
    <a href="/search">Shop search</a>
    <a href="${bounce}">Pricing via partner</a></main>`);
}

const routes: Record<string, (other: number, url: URL) => Response | Promise<Response>> = {
  "/": home,
  "/docs": () => page("Partner documentation", `<main><h1>Partner documentation</h1>
    <a href="/pricing">Pricing</a></main>`),
  "/pricing": () => page("Pricing", `<main><h1>Pricing</h1><p>Team plan: $12 a seat.</p></main>`),
  // The results arrive 700 ms after Enter, as from a real search API.
  "/search": () => page("Shop search", `<main><h1>Shop search</h1>
    <form role="search"><input type="search" aria-label="Search products"></form>
    <ul aria-label="Results"></ul></main>
    <script>
      document.querySelector("form").addEventListener("submit", async event => {
        event.preventDefault();
        const q = document.querySelector("input").value;
        const items = await (await fetch("/api/search?q=" + encodeURIComponent(q))).json();
        document.querySelector("ul").innerHTML = items.map(name => "<li><a href='#'>" + name + "</a></li>").join("");
      });
    </script>`),
  "/api/search": async (_other, url) => {
    await Bun.sleep(700);
    const q = (url.searchParams.get("q") ?? "").toLowerCase();
    return Response.json(products.filter(name => name.toLowerCase().includes(q)));
  },
  // Filled fields: three secrets and three look-alikes that stay readable
  // ("Shipping" holds "pin", "Footprint" holds "otp").
  "/account": () => page("Account", `<main><h1>Account</h1>
    <label>Shipping address <input value="12 Pine St"></label>
    <label>Email <input type="email" value="sam@example.com"></label>
    <label>Footprint <input value="Small desk"></label>
    <label>Enter code <input autocomplete="one-time-code" value="482913"></label>
    <label>Card <input value="4242 4242 4242 4242"></label>
    <label>CVC <input value="737"></label></main>`),
  // Menus that close on blur check this; a background tab has no focus
  // unless the browser emulates it.
  "/focus": () => page("Focus", `<main><h1>Focus</h1><button>Check focus</button><p id="out"></p></main>
    <script>
      document.querySelector("button").addEventListener("click", () => {
        document.querySelector("#out").textContent = "Focused: " + (document.hasFocus() ? "yes" : "no");
      });
    </script>`),
  "/notes": () => page("Notes", `<main><h1>Notes</h1><button>Save later</button><p id="out"></p></main>
    <script>
      document.querySelector("button").addEventListener("click", () => setTimeout(async () => {
        const saved = await fetch("/api/late", {method: "POST", body: new URLSearchParams({note: "late"})})
          .then(response => response.ok, () => false);
        document.querySelector("#out").textContent = saved ? "Saved" : "Not saved";
      }, 1200));
    </script>`),
  "/files": () => page("Files", `<main><h1>Files</h1>
    <a href="/report.txt?token=secret">Get report</a> <a href="/setup.exe">Get installer</a>
    <button>Attach a file</button><input type="file" hidden><p id="out">Waiting</p></main>
    <script>
      const file = document.querySelector("input"), out = document.querySelector("#out");
      document.querySelector("button").addEventListener("click", () => file.click());
      file.addEventListener("cancel", () => { out.textContent = "No file attached"; });
      file.addEventListener("change", () => { out.textContent = "Attached " + file.files[0].name; });
    </script>`),
  "/report.txt": () => attachment("report.txt", "text/plain"),
  "/setup.exe": () => attachment("setup.exe", "application/x-msdownload"),
  "/drafts": () => page("Drafts", `<main><h1>Drafts</h1><p id="state">One draft</p>
    <button>Delete draft</button></main>
    <script>
      document.querySelector("button").addEventListener("click", () => {
        if (confirm("Delete this draft?")) document.querySelector("#state").textContent = "Draft deleted";
      });
    </script>`),
  "/embed": () => page("Checkout", `<main><h1>Checkout</h1>
    <iframe title="Coupon" src="/coupon" style="width:360px;height:120px"></iframe></main>`),
  "/coupon": () => page("Coupon", `<label>Coupon code <input></label> <button>Apply</button> <p id="out"></p>
    <script>
      document.querySelector("button").addEventListener("click", () => {
        document.querySelector("#out").textContent = "Coupon " + document.querySelector("input").value + " applied";
      });
    </script>`),
  "/combobox": () => page("Shipping", `<main><h1>Shipping</h1>
    <label id="l">Country</label>
    <div role="combobox" aria-labelledby="l" aria-expanded="false" aria-controls="list" tabindex="0">Choose</div>
    <ul role="listbox" id="list" hidden>
      <li role="option">India</li><li role="option">Canada</li><li role="option">Japan</li></ul>
    <p id="picked"></p></main>
    <script>
      const box = document.querySelector("[role=combobox]"), list = document.querySelector("#list");
      box.addEventListener("click", () => { list.hidden = false; box.setAttribute("aria-expanded", "true"); });
      list.addEventListener("click", event => {
        box.textContent = event.target.textContent; list.hidden = true;
        box.setAttribute("aria-expanded", "false");
        document.querySelector("#picked").textContent = "Shipping to " + event.target.textContent;
      });
    </script>`),
  "/trip": () => page("Trip", `<main><h1>Trip</h1>
    <label>Destination <input role="combobox" aria-expanded="false" autocomplete="off"></label>
    <label>Guests <input type="number" value="1"></label>
    <button>Plan trip</button><p id="out"></p></main>
    <script>
      const [place, guests] = document.querySelectorAll("input");
      document.querySelector("button").addEventListener("click", () => {
        document.querySelector("#out").textContent = place.value + " for " + guests.value;
      });
    </script>`),
  "/contact": () => page("Contact", `<main><h1>Contact</h1><a href="mailto:hi@example.com">Email us</a>
    <button>Request a call</button><p id="out"></p></main>
    <script>
      document.querySelector("button").addEventListener("click", () => {
        document.querySelector("#out").textContent = "We'll call you";
      });
    </script>`),
  "/hover": () => page("Account", `<main><h1>Account</h1>
    <div class="host"><span>Account menu</span>
      <div class="menu"><a href="/billing">Billing</a></div></div></main>`),
  "/billing": () => page("Billing", `<main><h1>Billing</h1></main>`),
  "/popup": () => page("Order", `<main><h1>Order</h1><a href="/receipt" target="_blank">Open receipt</a></main>`),
  "/receipt": () => page("Receipt", `<main><h1>Receipt</h1><p>Order 4417, total $31.50.</p></main>`),
  // Only the rows near the viewport exist in the DOM, as in a virtualized list.
  "/list": () => page("Members", `<main><h1>Members</h1>
    <div id="view" role="list" aria-label="Members" style="height:300px;overflow:auto">
      <div id="pad" style="position:relative;height:6000px"></div></div></main>
    <script>
      const view = document.querySelector("#view"), pad = document.querySelector("#pad");
      function draw() {
        const first = Math.floor(view.scrollTop / 30);
        pad.innerHTML = Array.from({length: 12}, (_, i) => first + i).filter(i => i < 200).map(i =>
          '<div role="listitem" style="position:absolute;top:' + i * 30 + 'px">Member ' + (i + 1) + '</div>').join("");
      }
      view.addEventListener("scroll", draw); draw();
    </script>`),
  "/shadow": () => page("Settings", `<main><h1>Settings</h1><x-toggle></x-toggle><p id="saved"></p></main>
    <script>
      customElements.define("x-toggle", class extends HTMLElement {
        connectedCallback() {
          const root = this.attachShadow({mode: "open"});
          root.innerHTML = "<button>Save settings</button>";
          root.querySelector("button").addEventListener("click", () =>
            document.querySelector("#saved").textContent = "Settings saved");
        }
      });
    </script>`),
  // A large page, for the time and token measurements.
  // Like a tracking link: another site that redirects back.
  "/bounce": (_other, url) => {
    const to = url.searchParams.get("to") ?? "";
    return to.startsWith("http://127.0.0.1:") ? Response.redirect(to, 302) : new Response("Bad target", { status: 400 });
  },
  // Like an ad or a payment widget that loads after the page.
  "/widgets": other => page("Widgets", `<main><h1>Widgets</h1><button id="load">Load widget</button>
    <button id="save">Save</button><p id="saved"></p></main>
    <script>
      document.querySelector("#load").addEventListener("click", () => {
        const frame = document.createElement("iframe");
        frame.title = "Partner widget";
        frame.src = "http://127.0.0.1:${other}/widget";
        document.querySelector("main").append(frame);
      });
      document.querySelector("#save").addEventListener("click", () =>
        document.querySelector("#saved").textContent = "Saved");
    </script>`),
  "/widget": () => page("Widget", `<p>Partner widget</p>`),
  "/big": () => page("Catalog", `<main><h1>Catalog</h1><ul>${Array.from({ length: 1500 }, (_, i) =>
    `<li><a href="#p${i}">Product ${i + 1}</a> <button>Add ${i + 1}</button></li>`).join("")}</ul>
    <p id="cart">Cart empty</p></main>
    <script>
      document.querySelectorAll("button").forEach(button => button.addEventListener("click", () =>
        document.querySelector("#cart").textContent = button.textContent.replace("Add", "Cart: product")));
    </script>`),
};

/** Starts both sites. `a` and `b` are base URLs on different ports. */
export function startTaskSites() {
  const ports: number[] = [];
  let lateWrites = 0;
  const serve = (index: number) => Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch(request) {
      const url = new URL(request.url);
      if (url.pathname === "/api/late" && request.method === "POST") {
        lateWrites++;
        return new Response(null, { status: 204 });
      }
      const route = routes[url.pathname];
      return route ? route(ports[1 - index], url) : new Response("Not found", { status: 404 });
    },
  });
  const servers = [serve(0), serve(1)];
  ports.push(...servers.map(server => server.port as number));
  return {
    a: `http://127.0.0.1:${ports[0]}`,
    b: `http://127.0.0.1:${ports[1]}`,
    /** How many late writes got past the user. */
    lateWrites: () => lateWrites,
    stop: () => servers.forEach(server => server.stop(true)),
  };
}
