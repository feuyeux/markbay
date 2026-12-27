"use strict";

// Array order matches Chromium's three permanent roots in MarkBay. A browser
// can expose separate sets of these roots for cloud and device-only storage.
const roles = ["bookmarks-bar", "other", "mobile"];
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const changed = "收藏夹在确认后发生了变化。请重新检查。";
const backupKey = "markbay.last-backup";
const api = chrome.bookmarks;

function snapshot(nodes, ids = false) {
  return nodes.map(node => {
    const value = node.url === undefined ? snapshot(node.children, ids) : node.url;
    return ids ? [node.id, node.title, value] : [node.title, value];
  });
}

function tree(group, ids = false) {
  return group.roots.map(root => snapshot(root?.children ?? [], ids));
}

async function fingerprint(roots) {
  const data = new TextEncoder().encode(JSON.stringify(roots));
  const bytes = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
  return Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
}

async function groups() {
  const [root] = await api.getTree();
  const sets = new Map();
  for (const node of root.children) {
    const i = roles.indexOf(node.folderType);
    if (i < 0 || node.unmodifiable) continue;
    const scope = node.syncing === true ? "账号书签" : "本机书签";
    if (!sets.has(scope)) sets.set(scope, {scope, roots: [null, null, null]});
    const group = sets.get(scope);
    if (group.roots[i]) throw Error("发现多个同类型目录，无法安全识别。");
    group.roots[i] = node;
  }
  if (!sets.size) throw Error("此浏览器未提供可识别的书签目录。请更新 Chrome 或 Edge。");
  return [...sets.values()];
}

async function current(scope) {
  const group = (await groups()).find(g => g.scope === scope);
  if (!group) throw Error(changed);
  return group;
}

function assertWritable(group, desired) {
  if (!Array.isArray(desired) || desired.length !== roles.length) throw Error("任务格式错误。");
  function validate(nodes) {
    for (const [name, value] of nodes) {
      if (typeof name !== "string") throw Error("无效的书签标题。");
      if (Array.isArray(value)) validate(value);
      else if (typeof value !== "string" || !value.length) throw Error("无效的书签网址。");
    }
  }
  desired.forEach((nodes, i) => {
    if (!Array.isArray(nodes)) throw Error("目录格式错误。");
    if (!group.roots[i] && nodes.length) {
      throw Error("目标浏览器未开放对应目录（" + roles[i] + "），无法完整复制。");
    }
    validate(nodes);
  });
}

async function insert(parentId, [title, value], created) {
  const folder = Array.isArray(value);
  const node = await api.create(folder ? {parentId, title} : {parentId, title, url: value});
  if (created) created.push(node);
  if (folder) {
    for (const child of value) await insert(node.id, child);
  }
}

async function remove(node) {
  if (node.url === undefined) await api.removeTree(node.id);
  else await api.remove(node.id);
}

async function replace(preview, desired, progress) {
  const before = await current(preview.scope);
  if (!same(tree(before, true), tree(preview, true))) throw Error(changed);
  assertWritable(before, desired);
  const previous = tree(before);
  if (same(previous, desired)) return;
  // Synchronous local storage fails before any browser changes if it is full.
  const backup = JSON.stringify({scope: before.scope, roots: previous, time: Date.now()});
  localStorage.setItem(backupKey, backup);
  if (localStorage.getItem(backupKey) !== backup) throw Error("未能完成备份。");

  // Keep the old tree until every new URL and folder has survived a readback.
  const created = [];
  let deleting = false;
  try {
    progress("正在复制并校验新目录…");
    for (const [i, nodes] of desired.entries()) {
      for (const node of nodes) await insert(before.roots[i].id, node, created);
    }
    const staged = await current(before.scope);
    const combined = previous.map((old, i) => old.concat(desired[i]));
    if (!same(tree(staged), combined)) throw Error("浏览器返回的新增内容不一致。");
    const withIds = tree(staged, true);
    if (!same(withIds.map((nodes, i) => nodes.slice(0, previous[i].length)), tree(before, true))) {
      throw Error(changed);
    }
    progress("新目录校验通过，正在移除原有内容…");
    for (const root of before.roots) {
      for (const node of root?.children ?? []) {
        const [live] = await api.getSubTree(node.id);
        if (live.parentId !== root.id || !same(snapshot([live], true), snapshot([node], true))) {
          throw Error(changed);
        }
        deleting = true;
        await remove(node);
      }
    }
    if (!same(tree(await current(before.scope)), desired)) throw Error("替换后校验失败。");
  } catch (error) {
    if (!deleting) {
      // Never erase a pre-existing root on a creation failure.
      for (const node of created.reverse()) {
        try { await remove(node); } catch { throw Error("新增内容未完全撤销，请检查备份。"); }
      }
    }
    throw error;
  }
}
