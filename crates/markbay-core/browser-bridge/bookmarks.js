"use strict";

// Order matches MarkBay's three permanent roots: [bookmark_bar, other, synced/mobile].
const ROLES = ["bookmarks-bar", "other", "mobile"];
const LEGACY_ROOT_IDS = ["1", "2", "3"];
const api = chrome.bookmarks;

function roleIndex(node) {
  if (typeof node.folderType === "string") {
    return ROLES.indexOf(node.folderType);
  }
  return LEGACY_ROOT_IDS.indexOf(String(node.id));
}

async function readScopes() {
  const [root] = await api.getTree();
  const sets = {};
  for (const node of root.children ?? []) {
    if (node.unmodifiable) continue;
    const idx = roleIndex(node);
    if (idx < 0) continue;
    const scope = node.syncing === true ? "account" : "local";
    if (!sets[scope]) {
      sets[scope] = { scope, roots: [null, null, null] };
    }
    if (sets[scope].roots[idx]) {
      throw new Error("发现多个同类型书签根目录，已停止写入以保护数据。");
    }
    sets[scope].roots[idx] = node;
  }
  if (!sets.account && !sets.local) {
    throw new Error("此浏览器未暴露可识别的书签根目录，请升级 Chrome 或 Edge。");
  }
  return sets;
}

function serializeNode(node) {
  if (node.url === undefined) {
    return {
      id: String(node.id),
      title: node.title ?? "",
      dateAdded: typeof node.dateAdded === "number" ? Math.round(node.dateAdded) : null,
      dateGroupModified:
        typeof node.dateGroupModified === "number" ? Math.round(node.dateGroupModified) : null,
      children: (node.children ?? []).map(serializeNode),
    };
  }
  return {
    id: String(node.id),
    title: node.title ?? "",
    url: node.url,
    dateAdded: typeof node.dateAdded === "number" ? Math.round(node.dateAdded) : null,
  };
}

function serializeGroup(group) {
  return group.roots.map((root) => (root?.children ?? []).map(serializeNode));
}

function serializeAllScopes(sets) {
  const out = {};
  if (sets.account) out.account = serializeGroup(sets.account);
  if (sets.local) out.local = serializeGroup(sets.local);
  return out;
}

function pickScopeKey(sets, preferredScope) {
  if ((preferredScope === "local" || preferredScope === "account") && sets[preferredScope]) return preferredScope;
  throw new Error("浏览器未提供与 MarkBay 扫描结果对应的书签目录。请回到 MarkBay 重新扫描账号后再试。");
}

function validateDesired(group, desiredRoots) {
  if (!Array.isArray(desiredRoots) || desiredRoots.length !== ROLES.length) {
    throw new Error("同步任务根目录格式无效。");
  }
  function checkList(items) {
    if (!Array.isArray(items)) throw new Error("同步任务目录列表格式无效。");
    for (const item of items) {
      if (!item || typeof item !== "object" || typeof item.title !== "string") {
        throw new Error("无效的书签节点标题。");
      }
      if (Array.isArray(item.children)) {
        checkList(item.children);
      } else if (typeof item.url !== "string" || item.url.length === 0) {
        throw new Error("无效的书签网址。");
      }
    }
  }
  desiredRoots.forEach((items, i) => {
    checkList(items);
    if (!group.roots[i] && items.length > 0) {
      throw new Error("目标浏览器未开放目录 " + ROLES[i] + "，无法写入其中的书签。");
    }
  });
}

function sameNodeList(liveNodes, desiredNodes) {
  if (liveNodes.length !== desiredNodes.length) return false;
  for (let i = 0; i < liveNodes.length; i++) {
    const live = liveNodes[i];
    const want = desiredNodes[i];
    const liveFolder = live.url === undefined;
    const wantFolder = Array.isArray(want.children);
    if (liveFolder !== wantFolder) return false;
    if ((live.title ?? "") !== want.title) return false;
    if (liveFolder) {
      if (!sameNodeList(live.children ?? [], want.children)) return false;
    } else if (live.url !== want.url) {
      return false;
    }
  }
  return true;
}

function semanticEqual(group, desiredRoots) {
  return ROLES.every((_, i) => sameNodeList(group.roots[i]?.children ?? [], desiredRoots[i]));
}

function cloneDesiredTree(roots) {
  function cloneNode(item) {
    if (Array.isArray(item.children)) {
      return {
        id: typeof item.id === "string" ? item.id : null,
        title: item.title,
        children: item.children.map(cloneNode),
        _liveId: null,
      };
    }
    return {
      id: typeof item.id === "string" ? item.id : null,
      title: item.title,
      url: item.url,
      _liveId: null,
    };
  }
  return roots.map((items) => items.map(cloneNode));
}

function indexLiveNodes(group) {
  const map = new Map();
  function walk(parentId, nodes) {
    for (const node of nodes) {
      const isFolder = node.url === undefined;
      map.set(String(node.id), {
        node,
        isFolder,
        parentId: String(parentId),
        originalParentId: String(parentId),
      });
      if (isFolder && node.children) {
        walk(node.id, node.children);
      }
    }
  }
  for (const root of group.roots) {
    if (root && root.children) {
      walk(root.id, root.children);
    }
  }
  return map;
}

function matchExistingNodes(group, desiredRoots, liveById) {
  const claimed = new Set();

  // Pass 1a: Exact ID + kind match across the whole scope (preserves moved nodes too).
  function claimById(items) {
    for (const item of items) {
      const wantFolder = Array.isArray(item.children);
      if (item.id && !claimed.has(item.id)) {
        const hit = liveById.get(item.id);
        if (hit && hit.isFolder === wantFolder) {
          claimed.add(item.id);
          item._liveId = item.id;
        }
      }
      if (wantFolder) claimById(item.children);
    }
  }
  desiredRoots.forEach(claimById);

  // Pass 1b: Reuse unclaimed siblings in the same folder with matching content.
  function claimByContent(liveParent, items) {
    const candidates = liveParent?.children ?? [];
    for (const item of items) {
      const wantFolder = Array.isArray(item.children);
      if (!item._liveId) {
        let match = null;
        if (wantFolder) {
          match = candidates.find(
            (c) => c.url === undefined && !claimed.has(String(c.id)) && (c.title ?? "") === item.title
          );
        } else {
          match =
            candidates.find(
              (c) =>
                c.url !== undefined &&
                !claimed.has(String(c.id)) &&
                c.url === item.url &&
                (c.title ?? "") === item.title
            ) ??
            candidates.find(
              (c) => c.url !== undefined && !claimed.has(String(c.id)) && c.url === item.url
            );
        }
        if (match) {
          const id = String(match.id);
          claimed.add(id);
          item._liveId = id;
        }
      }
      if (wantFolder) {
        const nextLiveParent = item._liveId ? liveById.get(item._liveId)?.node ?? null : null;
        claimByContent(nextLiveParent, item.children);
      }
    }
  }
  desiredRoots.forEach((items, i) => claimByContent(group.roots[i], items));

  return claimed;
}

async function applyDesiredScope(preferredScope, rawDesiredRoots, expectedRoots) {
  const sets = await readScopes();
  const scopeKey = pickScopeKey(sets, preferredScope);
  const group = sets[scopeKey];
  validateDesired(group, rawDesiredRoots);

  if (semanticEqual(group, rawDesiredRoots)) {
    return { actualScope: scopeKey, scopes: serializeAllScopes(sets) };
  }

  if (expectedRoots != null && !semanticEqual(group, expectedRoots)) {
    throw new Error("浏览器书签已更新，请核对最新内容后重试。");
  }

  const desiredRoots = cloneDesiredTree(rawDesiredRoots);
  const liveById = indexLiveNodes(group);
  const claimed = matchExistingNodes(group, desiredRoots, liveById);

  // Step 2: Top-down ensure presence, move cross-parent items, and update metadata.
  async function ensureChildren(parentId, items) {
    for (let idx = 0; idx < items.length; idx++) {
      const item = items[idx];
      const wantFolder = Array.isArray(item.children);
      if (item._liveId) {
        const info = liveById.get(item._liveId);
        if (info.parentId !== String(parentId)) {
          await api.move(item._liveId, { parentId: String(parentId) });
          info.parentId = String(parentId);
        }
        if (wantFolder) {
          if ((info.node.title ?? "") !== item.title) {
            await api.update(item._liveId, { title: item.title });
          }
        } else if ((info.node.title ?? "") !== item.title || info.node.url !== item.url) {
          await api.update(item._liveId, { title: item.title, url: item.url });
        }
      } else {
        const created = await api.create(
          wantFolder
            ? { parentId: String(parentId), title: item.title }
            : { parentId: String(parentId), title: item.title, url: item.url }
        );
        item._liveId = String(created.id);
        claimed.add(item._liveId);
      }
      if (wantFolder) {
        await ensureChildren(item._liveId, item.children);
      }
    }
  }

  for (let i = 0; i < ROLES.length; i++) {
    const root = group.roots[i];
    if (root) {
      await ensureChildren(String(root.id), desiredRoots[i]);
    }
  }

  // Step 3: Remove unclaimed live nodes. Every claimed descendant was already moved out in Step 2.
  for (const [id, info] of liveById.entries()) {
    if (claimed.has(id)) continue;
    const parentAlsoUnclaimed =
      liveById.has(info.originalParentId) && !claimed.has(info.originalParentId);
    if (parentAlsoUnclaimed) continue;
    if (info.isFolder) {
      await api.removeTree(id);
    } else {
      await api.remove(id);
    }
  }

  // Step 4: Exact sibling order pass. Moves only from curIdx > i -> index: i (zero off-by-one ambiguity).
  const afterDelete = (await readScopes())[scopeKey];
  if (!afterDelete) throw new Error("浏览器书签作用域在同步期间发生变化。");

  async function enforceOrder(liveFolder, items) {
    const curIds = (liveFolder.children ?? []).map((c) => String(c.id));
    for (let i = 0; i < items.length; i++) {
      const wantId = items[i]._liveId;
      const curIdx = curIds.indexOf(wantId);
      if (curIdx < 0) {
        throw new Error("同步期间丢失了目标书签节点。");
      }
      if (curIdx > i) {
        await api.move(wantId, { parentId: String(liveFolder.id), index: i });
        curIds.splice(curIdx, 1);
        curIds.splice(i, 0, wantId);
      }
    }
    const childMap = new Map((liveFolder.children ?? []).map((c) => [String(c.id), c]));
    for (const item of items) {
      if (Array.isArray(item.children)) {
        const liveChild = childMap.get(item._liveId);
        if (liveChild) {
          await enforceOrder(liveChild, item.children);
        }
      }
    }
  }

  for (let i = 0; i < ROLES.length; i++) {
    const root = afterDelete.roots[i];
    if (root) {
      await enforceOrder(root, desiredRoots[i]);
    }
  }

  // Step 5: Readback verification.
  const finalSets = await readScopes();
  const verified = finalSets[scopeKey];
  if (!verified || !semanticEqual(verified, rawDesiredRoots)) {
    throw new Error("浏览器书签回读校验不一致。");
  }
  return { actualScope: scopeKey, scopes: serializeAllScopes(finalSets) };
}
