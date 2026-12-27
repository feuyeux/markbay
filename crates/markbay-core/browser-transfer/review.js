"use strict";
const el = id => document.getElementById(id);
const browser = navigator.userAgent.includes("Edg/") ? "Edge" : "Chrome";
const statusText = text => { el("message").textContent = text; };
const loadTask = async () => {
  const response = await fetch("task.json", {cache: "no-store"});
  if (!response.ok) throw Error("请先在 MarkBay 中生成替换任务。");
  return response.json();
};

function describe(roots) {
  let folders = 0, links = 0;
  function walk(nodes) {
    for (const [, value] of nodes) {
      if (Array.isArray(value)) { folders++; walk(value); }
      else links++;
    }
  }
  roots.forEach(walk);
  return links + " 条书签，" + folders + " 个文件夹";
}

let task, choices, desired;
function previewChoice() {
  const {group} = choices[el("targets").selectedIndex];
  el("summary").textContent = describe(tree(group)) + "  →  " + describe(desired);
  el("agree").checked = false;
  el("apply").disabled = true;
  el("agree").disabled = true;
  try {
    assertWritable(group, desired);
    if (same(tree(group), desired)) {
      statusText("浏览器中的目录、顺序和网址已经一致。");
      return;
    }
    statusText(desired.every(root => !root.length)
      ? "注意！源账号为空，确认后将清空目标收藏夹。"
      : "替换前请等待浏览器同步完成，并停止在其他设备上编辑书签。");
    el("agree").disabled = false;
  } catch (e) { statusText(e.message); }
}

async function review(restore) {
  el("review").hidden = true;
  el("restore").hidden = !localStorage.getItem(backupKey);
  el("heading").textContent = restore ? "恢复当前浏览器的备份" : "检查 " + browser + " 收藏夹";
  try {
    const sets = await groups();
    choices = [];
    if (restore) {
      const backup = JSON.parse(localStorage.getItem(backupKey));
      task = null;
      desired = backup.roots;
      el("source").textContent = "备份时间  " + new Date(backup.time).toLocaleString();
      choices = sets.filter(g => g.scope === backup.scope).map(group => ({group, label: browser}));
    } else {
      task = await loadTask();
      desired = task.roots;
      el("source").textContent = "来源  " + task.source + " · " + describe(desired);
      for (const group of sets) {
        const digest = await fingerprint(tree(group));
        const matches = task.targets.filter(t => t.browser === browser && t.digest === digest);
        if (matches.length) choices.push({group, label: matches.map(t => t.label).join(" / ")});
      }
      if (!choices.length && sets.some(g => same(tree(g), desired))) {
        statusText("此窗口已存在与来源一致的收藏夹。请核对账号与存储位置。");
        return;
      }
    }
    if (!choices.length) throw Error("当前账号或收藏夹与预览不符，未写入。请核对浏览器账号，等待同步完成，在 MarkBay 重新扫描并重新生成任务。");
    el("targets").replaceChildren(...choices.map(({group, label}) => new Option(label + " · " + group.scope)));
    el("review").hidden = false;
    previewChoice();
  } catch (e) { statusText(e.message); }
}

async function apply() {
  if (el("apply").disabled || !el("agree").checked) return;
  const {group} = choices[el("targets").selectedIndex];
  el("review").hidden = true;
  el("apply").disabled = el("reload").disabled = el("restore").disabled = true;
  try {
    await navigator.locks.request("markbay-transfer", async () => {
      if (task && !same(task, await loadTask())) throw Error("MarkBay 任务已更新，请重新检查。");
      await replace(group, desired, statusText);
      statusText("正在复查浏览器中的收藏夹…");
      await new Promise(resolve => setTimeout(resolve, 2000));
      if (!same(tree(await current(group.scope)), desired)) throw Error("浏览器再次更改了收藏夹，请检查同步状态。");
    });
    el("heading").textContent = "已在 " + browser + " 中替换并回读验证";
    statusText(describe(desired) + "。请回到 MarkBay 重新扫描。云端同步进度请在浏览器中核对。");
  } catch (e) {
    el("heading").textContent = "替换未完成";
    statusText(e.message + " 请检查当前目录，必要时恢复上次备份。");
  }
  el("restore").hidden = !localStorage.getItem(backupKey);
  el("reload").disabled = el("restore").disabled = false;
}
el("agree").onchange = () => { el("apply").disabled = !el("agree").checked; };
el("targets").onchange = previewChoice;
el("reload").onclick = () => location.reload();
el("restore").onclick = () => review(true);
el("apply").onclick = apply;
review(false);
