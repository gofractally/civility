// The common client sends typed calls only to this app's own plugin.
// Authenticated origin comes from the broker. Never walk unmarked document text.
(() => {
    "use strict";
    if (window.Civility) return;
    const selector = "[data-civility]";
    let generation = 0;
    let guestUrl, reportPanel;
    const bridge = import("/common/common-lib.js").then(async ({clientPlugin, account, siblingUrl}) => {
        if (typeof siblingUrl === "function") guestUrl = siblingUrl(null, "civility", "/report");
        await account.ready;
        let user = account.current;
        account.on("change", next => {
            if (user === next) return;
            user = next;
            generation++;
            reportPanel?.remove();
            // Do not submit stale private messages under the next account.
            for (const el of document.querySelectorAll(selector)) reset(el);
        });
        const plugin = clientPlugin();
        plugin.on("civility_notice", ({action}) => notice(action));
        return plugin;
    }).catch(() => null);

    let advisory;
    let timer;
    function notice(action) {
        if (!document.body || (action !== 1 && action !== 4)) return;
        if (!advisory?.isConnected) {
            advisory = document.createElement("div");
            advisory.className = "civility-advisory";
            advisory.setAttribute("role","status");
            document.body.append(advisory);
        }
        advisory.textContent = action === 1
            ? "Civility flagged this wording. Your settings allow it."
            : "Civility could not check this text. Your submission can continue.";
        clearTimeout(timer);
        timer = setTimeout(() => { advisory?.remove(); advisory = null; }, 6000);
    }
    const utf8 = new TextEncoder();
    // 64 KiB maximum per call. Never split a Unicode scalar between chunks.
    function* chunks(text) {
        let i=0;
        while (i < text.length) {
            let end = Math.min(i+65536,text.length);
            if (utf8.encode(text.slice(i,end)).length > 65536) end = i+16000;
            if (end < text.length && /[\ud800-\udbff]/.test(text[end-1])) --end;
            yield text.slice(i,end);
            i=end;
        }
    }
    // A URL is only an identifier after the app's public route check. An
    // opaque ID must never be interpreted as a link by the receiving plugin.
    function opaque(item) { return /^https?:/i.test(item.trim()) ? "" : item; }
    function linkedScope(scope, suffix) {
        if (!suffix) return scope;
        return utf8.encode(scope + suffix).length <= 256 ? scope + suffix : suffix;
    }
    async function check(text, author, scope, item, outgoing, current, path) {
        if (!text.trim()) return 0;
        const plugin = await bridge;
        if (!plugin) return 4;
        const valid = /^[a-z0-9.+_-]{1,64}$/;
        author = valid.test(author) ? author : "";
        const link = outgoing ? "" : evidence(path);
        if (!link) item = !author || outgoing || utf8.encode(item).length > 480 ? "" : opaque(item);
        if (utf8.encode(scope).length > 256) scope = "";
        // Event and listing titles share a URL with the body. Their
        // templates mark only the body with a separate opaque item ID.
        if (link && !item && (scope === "event" || scope === "listing")) {
            scope = linkedScope(scope, "#title");
        }
        let result=0, index=0;
        const rank = [0,1,3,4,2];
        for (const piece of chunks(text)) {
            if (!current()) return 4;
            // Every chunk must address the *same* reported resource.
            const id = link || (item && index ? item+"#"+index : item);
            const part = link && index ? linkedScope(scope, "#"+index) : scope;
            ++index;
            let action;
            try {
                action = await plugin.call("civility", {text:piece, author, scope:part, item:id, outgoing});
            } catch { action=4; }
            if (!Number.isInteger(action) || action<0 || action>4) action=4;
            if (rank[action] > rank[result]) result=action;
            if (result===3 || (outgoing && result===2)) break;
        }
        return result;
    }

    const records = new WeakMap();
    const owners = new WeakMap();
    const pending = new Set();
    let active=0;
    function reset(el) {
        const old=records.get(el);
        old?.caption?.remove();
        pending.delete(el);
        records.delete(el);
        delete el.dataset.civState;
    }
    // Opt-in view method. The reply is an extensible PSSZ record with fixed fields.
    async function reputation(author) {
        if (typeof author !== "string" || !/^[a-z0-9.+_-]{1,64}$/.test(author)) throw Error("Choose a valid account.");
        const at = generation;
        const plugin = await bridge;
        if (!plugin || at !== generation) throw Error("Civility is unavailable.");
        let bytes;
        try { bytes = await plugin.call("civility_reputation", {author}); }
        catch { throw Error("This app could not get a Civility recommendation."); }
        if (at !== generation) throw Error("Account changed.");
        if (!(bytes instanceof Uint8Array) || bytes.length !== 12 || bytes[0] !== 11 ||
            bytes[1] > 1 || bytes[2] > 100 || bytes[11] > 1) throw Error("Invalid recommendation.");
        const view = new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
        return Object.freeze({known:!!bytes[1], score:bytes[2], voices:view.getUint32(3,true),
            findings:view.getUint32(7,true), limited:!!bytes[11]});
    }

    const chatView = location.hostname.startsWith("chat.");
    async function reportCounts({author="",link=""}={}) {
        if (typeof author !== "string" || typeof link !== "string" || (!author && !link) ||
            (author && !/^[a-z0-9.+_-]{1,64}$/.test(author))) throw Error("Choose an account or a public link.");
        if (link) {
            const target=new URL(link);
            if (chatView) {
                const path = target.pathname + target.hash;
                const id = evidence(path);
                if (!id || (link !== id && link !== location.origin + path)) throw Error("Choose a public Chat post.");
                link = id;
            } else if (target.protocol!=="https:" || target.port || target.origin!==location.origin || target.username ||
                target.password || target.href!==link || utf8.encode(link).length>512 ||
                (target.pathname==="/" && !target.hash && !target.search)) throw Error("Choose a public link in this app.");
        }
        const at = generation;
        const plugin = await bridge;
        if (!plugin || at !== generation) throw Error("Civility is unavailable.");
        let bytes;
        try { bytes = await plugin.call("civility_report_counts", {author,link}); }
        catch { throw Error("This app could not get Civility report counts."); }
        if (at !== generation) throw Error("Account changed.");
        if (!(bytes instanceof Uint8Array) || bytes.length !== 17 || bytes[0] !== 16)
            throw Error("Invalid report counts.");
        const view = new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
        return Object.freeze({reports:view.getUint32(1,true), reporters:view.getUint32(5,true),
            testimony:view.getUint32(9,true), findings:view.getUint32(13,true)});
    }

    // Exact, app-produced public routes only. Never copy window.location or
    // an arbitrary anchor, because the current page might contain a secret.
    const routes = Object.freeze({
        chat: /^\/rooms\/[a-z0-9](?:[a-z0-9-]{0,22}[a-z0-9])?\/[a-z][a-z0-9-]{1,30}[a-z0-9]#post-([1-9]\d{0,19})$/,
        forum: /^\/c\/[a-z0-9-]+\/t\/[1-9]\d*(?:\/[1-9]\d*)?$/,
        wiki: /^\/#s\/[1-9]\d*\/p\/[1-9]\d*(?:\/discussion\/[1-9]\d*)?$/,
        tickets: /^\/#event\/[1-9]\d*$/,
        devstore: /^\/#listing\/[1-9]\d*$/,
        appstore: /^\/app\/[a-z0-9-]+#review\/[a-z0-9.+_-]+\/\d+$/,
    });
    function evidence(path) {
        if (!path || typeof path !== "string" || location.protocol !== "https:" ||
            !location.hostname.includes(".") || (location.port && !chatView) || location.username || location.password) return "";
        const app = location.hostname.split(".")[0];
        const match = Object.hasOwn(routes, app) && routes[app].exec(path);
        if (!match || (chatView && (path.includes("--") || BigInt(match[1]) > 0xffffffffffffffffn))) return "";
        try {
            const url = new URL(path,location.origin);
            if (url.origin !== location.origin || url.username || url.password ||
                url.search || url.pathname+url.hash !== path || utf8.encode(url.href).length > 512) return "";
            // Validate against the actual origin first. Chat's on-chain identifier
            // excludes the local node port. Reviewers open it through their node.
            if (chatView) url.port = "";
            return url.href;
        } catch { return ""; }
    }
    let focused;
    function focusEvidence(el,state) {
        const link=evidence(state.path);
        if (!link || link !== location.href || focused === link ||
            !["comment","review","listing"].includes(state.scope)) return;
        const target=el.closest("section.comment,li[data-testid=review],article") || state.caption;
        if (!target) return;
        requestAnimationFrame(()=>{
            if (focused === link || !target.isConnected || records.get(el)!==state || location.href!==link) return;
            focused=link;
            target.scrollIntoView({block:"center"});
            target.classList.add("civility-target");
            setTimeout(()=>target.classList.remove("civility-target"),5000);
        });
    }
    window.addEventListener("hashchange",()=>{
        focused=undefined;
        document.querySelectorAll("[data-civ-link]").forEach(el=>{
            const state=records.get(el);
            if (state?.caption) focusEvidence(el,state);
        });
    });

    // A private draft contains identifiers and any description the user entered.
    // Never include an automatic quotation, screenshot or nearby private text.
    function reportStatus(message, proceed, guest) {
        reportPanel?.remove();
        const panel = document.createElement("div");
        reportPanel = panel;
        panel.className = "civility-advisory civility-report-panel";
        panel.setAttribute("role", "status");
        panel.textContent = message;
        function control(label, handler) {
            const button = document.createElement("button");
            button.type = "button";
            button.textContent = label;
            button.addEventListener("click", () => { panel.remove(); handler?.(); });
            panel.append(button);
            return button;
        }
        const next = proceed ? control("Proceed", proceed) : null;
        if (guest) {
            const link = document.createElement("a");
            link.textContent = "Guest report";
            link.href = guest;
            link.target = "_blank";
            link.rel = "noopener noreferrer";
            panel.append(link);
        }
        control("Dismiss");
        document.body.append(panel);
        next?.focus();
    }
    const testimony = "This content is private, restricted or has no public link. Your report will use your testimony.";
    async function report({author="",scope="",item="",description="",path=""}={}) {
        const at = generation;
        const current = () => at === generation;
        const plugin = await bridge;
        if (!current()) return false;
        const url = evidence(path);
        const reason = url ? "A public link is included." : testimony;
        let guest = guestUrl;
        if (url && guestUrl) {
            const form=new URL(guestUrl);
            // Only public fields ever leave the application in a guest URL.
            form.searchParams.set("url",url);
            form.searchParams.set("app",location.hostname.split(".")[0]);
            if (author) form.searchParams.set("author",author);
            if (scope) form.searchParams.set("scope",scope);
            form.searchParams.set("item",url);
            guest=form.href;
        }
        try {
            if (!plugin || ![author,scope,item,description].every(x => typeof x === "string")) {
                throw Error("Unavailable");
            }
            // The item slot is either an approved permalink or a local, opaque ID.
            const id=url || opaque(item);
            const opened = await plugin.call("civility_report", {author,scope,item:id,description});
            if (!current()) return false;
            reportStatus(opened === true ? "Report reviewed in Civility." : "Report dismissed.");
            return opened === true;
        } catch (error) {
            if (!current()) return false;
            const need = error?.needs;
            if (need?.app === "civility" && typeof need.hop === "string" && need.hop && typeof plugin?.proceed === "function") {
                reportStatus(reason+" Open Civility to review?", () => {
                    if (current()) plugin.proceed(need);
                },guest);
            } else {
                reportStatus(reason+" Unable to open Civility here.",undefined,guest);
            }
            return false;
        }
    }
    function caption(el, state, action) {
        // Chat keeps Report in its message menu. Offer a second entry point
        // only beside a warning. Moderation and reveal controls are independent.
        const {author="", scope, item="", menu} = state;
        const inlineReport = scope && (!chatView || (item.trim() && menu !== "none" &&
            (menu !== "true" || action === 1)));
        if (!action && !inlineReport) return;
        const outer = el.closest("a, button, label, [role=button]") || el;
        const ui = document.createElement("span");
        ui.className="civility-caption";
        ui.textContent = ["","Civility warning","Filtered by Civility","Hidden by Civility","Text unchecked"][action];
        state.caption=ui;
        owners.set(ui, el);
        if (action===2 || action===4) {
            const button = document.createElement("button");
            button.type="button";
            button.textContent="Show";
            button.addEventListener("click",e=>{
                e.preventDefault();
                e.stopPropagation();
                if (!el.isConnected || records.get(el)!==state) return;
                const show = el.dataset.civState !== "shown";
                el.dataset.civState = show ? "shown" : "optional";
                button.textContent = show ? "Hide" : "Show";
                button.setAttribute("aria-expanded",String(show));
            });
            button.setAttribute("aria-expanded","false");
            ui.append(button);
        }
        if (inlineReport) {
            const flag = document.createElement("button");
            flag.type = "button";
            flag.className = "civility-report";
            const linked = !!evidence(state.path);
            flag.textContent = chatView || linked ? "Report" : "Report as testimony";
            flag.setAttribute("aria-label", "Report " + scope + (author ? " by " + author : ""));
            flag.title = linked ? "Report with a public link in Civility" : testimony;
            flag.addEventListener("click", async e => {
                e.preventDefault();
                e.stopPropagation();
                if (!el.isConnected || records.get(el)!==state || flag.disabled) return;
                flag.disabled = true;
                try { await report({author, scope, item, path:state.path}); }
                finally { flag.disabled = false; }
            });
            ui.append(flag);
        }
        if (!action) ui.classList.add("civility-allowed");
        outer.after(ui);
    }
    function enqueue(el, force = false) {
        if(!el.isConnected) return;
        const old = records.get(el);
        const source = el.dataset;
        if (!force && old && old.caption?.isConnected !== false && old.scope === source.civility &&
            old.author === source.civAuthor && old.item === source.civItem && old.path === source.civLink &&
            old.menu === source.civMenu && old.value === el.textContent && !el.parentElement?.closest(selector)) return;
        reset(el);
        if(!el.matches(selector)) return;
        // Ignore a nested annotation inside rich text. Only the outer source
        // supplied by the app is authoritative.
        if(el.parentElement?.closest(selector)) return;
        const state = {scope: source.civility, author: source.civAuthor, item: source.civItem,
            path:source.civLink, menu:source.civMenu, value:el.textContent};
        records.set(el,state);
        el.dataset.civState="waiting";
        pending.add(el);
        queueMicrotask(pump);
    }
    async function inspect(el, state) {
        const current=()=>el.isConnected && records.get(el)===state;
        const scope = state.menu === "true" && state.scope === "message" && state.item
            ? "message:advisory" : state.scope || "";
        const action=await check(state.value || "",state.author || "",scope,state.item || "",false,current,state.path).catch(()=>4);
        if (!current()) return;
        el.dataset.civState=["allow","warn","optional","hidden","optional"][action];
        if (action || state.scope) caption(el,state,action);
        focusEvidence(el,state);
    }
    function pump() {
        while (active<2 && pending.size) {
            const el=pending.values().next().value;
            pending.delete(el);
            if(!el.isConnected) continue;
            ++active;
            inspect(el,records.get(el)).finally(()=>{ --active; pump(); });
        }
    }
    function collect(root, set) {
        if (root.nodeType!==1) return;
        if(root.matches(selector)) set.add(root);
        root.querySelectorAll(selector).forEach(el=>set.add(el));
    }
    const observer=new MutationObserver(changes=>{
        const affected=new Set();
        for (const m of changes) {
            const owner=m.target.nodeType===1?m.target:m.target.parentElement;
            if (m.type==="attributes") affected.add(m.target);
            const container=owner?.closest(selector);
            if(container) affected.add(container);
            for (const child of m.removedNodes) {
                const el=owners.get(child);
                if(el && el.isConnected && records.get(el)?.caption===child) affected.add(el);
                collect(child,affected);
            }
            for (const child of m.addedNodes) collect(child,affected);
        }
        for (const el of affected) el.isConnected?enqueue(el):reset(el);
    });
    function refresh() { document.querySelectorAll(selector).forEach(el=>enqueue(el,true)); }
    window.Civility=Object.freeze({
        refresh, report, reputation, reportCounts,
        async before(text,scope="text") {
            if (typeof text!=="string") throw Error("Civility needs text.");
            const at = generation;
            const action = await check(text,"",scope,"",true,()=>at === generation);
            if (at !== generation) throw Error("Account changed. Review your text before sending again.");
            if(action===2 || action===3) throw Error("Civility stopped this submission. Edit your text or adjust your personal moderation preferences.");
            notice(action);
        },
    });
    document.documentElement.classList.add("civility-active");
    observer.observe(document.documentElement,{subtree:true,childList:true,characterData:true,attributes:true,
        attributeFilter:["data-civility","data-civ-author","data-civ-item","data-civ-link","data-civ-menu"]});
    document.addEventListener("visibilitychange",()=>{ if(!document.hidden) refresh(); });
    window.addEventListener("pageshow",e=>{ if(e.persisted) refresh(); });
    refresh();
})();
