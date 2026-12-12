<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { formatSize, useAppStore } from "../stores/app";
import { useDialogStore } from "../stores/dialog";
import type { InstallProgress, ReleaseInfo } from "../types";

const { t } = useI18n();
const store = useAppStore();
const dialog = useDialogStore();
const supportType = ref("");

// 标记已安装：按索引记录 id（vendor@version）与包 id 匹配。
// CLI 与 GUI 的安装目录名策略一致（都是 vendor@version），但匹配仍按
// 索引 id——目录名只是展示值。
const installedIds = computed(
  () =>
    new Set(
      store.localJdks.map((j) => j.id).filter((id): id is string => !!id),
    ),
);

function isInstalled(r: ReleaseInfo): boolean {
  return installedIds.value.has(r.id);
}

// 下载目录里已有归档的包：下载按钮置灰为「已下载」，安装可直接复用
function isDownloaded(r: ReleaseInfo): boolean {
  return store.downloadedIds.includes(r.id);
}

function progressOf(r: ReleaseInfo) {
  return store.installStates[r.id];
}

// 列内速度用最紧凑形式（如 12.3M/s），列宽有限
function compactSpeed(r: ReleaseInfo): string {
  const s = progressOf(r)?.speed;
  if (!s) return "";
  const text = formatSize(s).replace(/\s+/g, "");
  return `${text.replace(/([KMGT])B/, "$1")}/s`;
}

// 环形进度：半径 8 的周长固定，dashoffset 控制已填充比例
const RING_LEN = 2 * Math.PI * 8;
function ringOffset(percent: number): number {
  return RING_LEN * (1 - Math.min(100, Math.max(0, percent)) / 100);
}

// 点击"失败"弹出完整错误（打包版没有控制台日志，这是唯一的错误出口）
function showError(p: InstallProgress) {
  dialog.alert({
    title: t("available.failed"),
    message: p.message || "unknown error",
    kind: "error",
  });
}

function load() {
  store.loadReleases();
}

onMounted(load);

// 全量数据一次拉取，切换发行版/压缩格式才需要重新请求；
// 大版本、维护状态筛选在本地完成（store.releases getter），零网络请求
watch(() => [store.filters.vendor, store.filters.archiveType], load);

watch(
  () => store.filters.maintainedOnly,
  () => {
    // 切换维护筛选后，若当前大版本不在列表中则重置为最新 LTS
    if (
      store.filters.featureVersion != null &&
      !store.featureVersions.includes(store.filters.featureVersion)
    ) {
      store.filters.featureVersion = store.featureVersions[0] ?? null;
    }
  },
);

function isLts(fv: number): boolean {
  return (
    store.majorVersions.find((m) => m.majorVersion === fv)?.termOfSupport.toUpperCase() ===
    "LTS"
  );
}

// store.releases 已按版本降序排序，这里只叠加支持类型筛选
const sortedReleases = computed(() => {
  const st = supportType.value;
  return store.releases.filter(
    (r) => !st || r.termOfSupport.toLowerCase() === st,
  );
});

// 行内支持类型标签：LTS 高亮，MTS/STS 原样小字
function supportLabel(term: string): string {
  return term || "-";
}

// 行内厂商列：api_name → 发行商显示名（下拉数据里带友好名称），缺失时原样
const distNames = computed(
  () => new Map(store.distributions.map((d) => [d.apiName, d.name])),
);
function vendorName(r: ReleaseInfo): string {
  return distNames.value.get(r.distribution) ?? r.distribution;
}
</script>

<template>
  <div class="view">
    <div class="page-header">
      <h2>{{ t("nav.all") }}</h2>
      <span class="muted">{{ t("available.count", { n: sortedReleases.length }) }}</span>
      <div class="spacer" />
      <button class="btn-ghost btn-sm" @click="load">
        {{ t("available.refresh") }}
      </button>
    </div>

    <div v-if="store.registryError" class="registry-error">
      <span>{{ t("available.loadFailed", { msg: store.registryError }) }}</span>
      <button class="btn-ghost btn-sm" @click="store.loadRegistryMeta()">
        {{ t("common.refresh") }}
      </button>
    </div>

    <div class="filters">
      <div class="filter">
        <label>{{ t("available.vendor") }}</label>
        <select v-model="store.filters.vendor" class="w-vendor">
          <option v-for="d in store.distributions" :key="d.apiName" :value="d.apiName">
            {{ d.name }}
          </option>
        </select>
      </div>
      <div class="filter">
        <label>{{ t("available.featureVersion") }}</label>
        <select v-model="store.filters.featureVersion" class="w-major">
          <option :value="null">{{ t("available.all") }}</option>
          <option v-for="fv in store.featureVersions" :key="fv" :value="fv">
            {{ fv }}
            <template v-if="isLts(fv)"> · {{ t("available.lts") }}</template>
          </option>
        </select>
      </div>
      <div class="filter">
        <label>{{ t("available.supportType") }}</label>
        <select v-model="supportType" class="w-archive">
          <option value="">{{ t("available.all") }}</option>
          <option value="lts">LTS</option>
          <option value="mts">MTS</option>
          <option value="sts">STS</option>
        </select>
      </div>
      <div class="filter">
        <label>{{ t("available.archive") }}</label>
        <select v-model="store.filters.archiveType" class="w-archive">
          <option value="zip">zip</option>
          <option value="tar.gz">tar.gz</option>
        </select>
      </div>
      <label class="checkbox">
        <input v-model="store.filters.maintainedOnly" type="checkbox" />
        {{ t("available.maintainedOnly") }}
      </label>
    </div>

    <div
      v-if="store.releasesLoading || store.registryLoading"
      class="state"
    >
      <span class="spin" />
      <span class="loading-text">{{ t("common.loading") }}</span>
    </div>

    <div v-else-if="store.releasesError" class="state error">
      {{ t("available.loadFailed", { msg: store.releasesError }) }}
    </div>

    <div v-else-if="sortedReleases.length === 0" class="state muted-state">
      {{ t("available.noData") }}
    </div>

    <div v-else class="table-scroll">
      <table class="table">
      <thead>
        <tr>
          <th>{{ t("available.colName") }}</th>
          <th>{{ t("available.colVendor") }}</th>
          <th>{{ t("available.colDistVersion") }}</th>
          <th>{{ t("available.colVersion") }}</th>
          <th>{{ t("available.colType") }}</th>
          <th>{{ t("available.colSize") }}</th>
          <th>{{ t("available.colAction") }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="r in sortedReleases" :key="r.id">
          <td class="mono name-cell" :title="r.id">
            {{ r.distribution }}@{{ r.javaVersion }}
          </td>
          <td class="dist-cell">
            <span :title="vendorName(r)">{{ vendorName(r) }}</span>
          </td>
          <td class="muted">{{ r.distributionVersion || "-" }}</td>
          <td class="mono">{{ r.javaVersion }}</td>
          <td>
            <span v-if="isLts(parseInt(r.javaVersion, 10))" class="pill pill-ok">LTS</span>
            <span v-else class="muted">{{ supportLabel(r.termOfSupport) }}</span>
          </td>
          <td class="muted">{{ formatSize(r.size) }}</td>
          <td class="actions">
            <template v-if="progressOf(r)">
              <span v-if="progressOf(r)!.stage === 'download'" class="dl-row">
                <span class="dl-main">
                  <span class="ring-wrap">
                    <svg class="ring" viewBox="0 0 20 20">
                      <circle class="ring-bg" cx="10" cy="10" r="8" />
                      <circle
                        class="ring-fill"
                        cx="10"
                        cy="10"
                        r="8"
                        :stroke-dasharray="RING_LEN"
                        :stroke-dashoffset="ringOffset(progressOf(r)!.percent)"
                      />
                    </svg>
                  </span>
                  <span class="dl-percent">{{ progressOf(r)!.percent.toFixed(0) }}%</span>
                  <span class="dl-speed" :title="compactSpeed(r)">{{ compactSpeed(r) }}</span>
                </span>
                <button
                  class="btn-compact"
                  :title="t('common.cancel')"
                  @click="store.cancelTask(r.id)"
                >
                  ×
                </button>
              </span>
              <span v-else-if="progressOf(r)!.stage === 'prepare'" class="loading-row">
                <span class="spin" /> {{ t("available.preparing") }}
              </span>
              <span v-else-if="progressOf(r)!.stage === 'extract'" class="loading-row">
                <span class="spin" /> {{ t("available.extracting") }}
              </span>
              <span v-else-if="progressOf(r)!.stage === 'done'" class="done">
                ✓ {{ t("available.done") }}
              </span>
              <span v-else-if="progressOf(r)!.stage === 'cancelled'" class="muted">
                {{ t("available.cancelled") }}
              </span>
              <span
                v-else
                class="failed clickable"
                :title="progressOf(r)!.message"
                @click="showError(progressOf(r)!)"
              >
                {{ t("available.failed") }}:
                <span class="err-text">{{ progressOf(r)!.message }}</span>
              </span>
            </template>
            <template v-else>
              <!-- 下载在前：可只下载压缩包；之后点「安装」会复用已校验的包，直接解压 -->
              <button
                class="btn-ghost btn-sm"
                :disabled="isDownloaded(r) || !r.directlyDownloadable"
                :title="r.directlyDownloadable ? undefined : t('available.licenseRequired')"
                @click="store.downloadOnly(r)"
              >
                {{ isDownloaded(r) ? t("available.downloaded") : t("available.downloadOnly") }}
              </button>
              <button
                class="btn-primary btn-sm"
                :disabled="isInstalled(r) || !r.directlyDownloadable"
                :title="r.directlyDownloadable ? undefined : t('available.licenseRequired')"
                @click="store.install(r)"
              >
                {{ isInstalled(r) ? t("available.installed") : t("available.install") }}
              </button>
            </template>
          </td>
        </tr>
      </tbody>
    </table>
    </div>
  </div>
</template>

<style scoped>
/* 纯自适应（浏览器自动布局）：各列宽度由内容决定，表格铺满容器时
   富余宽度按各列内容宽度比例分摊——空白均匀、任何内容都不截断。
   全表不换行：折行会让列被压向最小宽度，出现 "370.8 MB" 断成两行；
   内容总宽超出窗口时由 table-scroll 横向滚动兜底 */
.table th,
.table td {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 名称列超长的值截断省略，悬停 title 可看全名 */
.name-cell {
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 列宽按「内容宽度 + 相同留白」反推百分比，让每列右侧留白接近，
   列间隔因此均匀；整表随窗口等比缩放，换设备不变形。
   fixed 布局保证百分比精确生效，内容超出时由单元格 ellipsis 截断 */
/* fixed 布局下单元格 min-width 不生效，用表格最小宽度保证各列不塌陷：
   操作列 13% 在 1000px 时约 130px，足够放下两个按钮 */
.table {
  table-layout: fixed;
  min-width: 1000px;
}

.table th:nth-child(1) {
  width: 18%;
}

.table th:nth-child(2) {
  width: 15%;
}

.table th:nth-child(3) {
  width: 13%;
}

.table th:nth-child(4) {
  width: 13%;
}

.table th:nth-child(5) {
  width: 14%;
}

.table th:nth-child(6) {
  width: 14%;
}

.table th:nth-child(7) {
  width: 13%;
}

/* 操作列内容右对齐：按钮贴住表格右边缘；表头保持左对齐 */
.actions {
  text-align: right;
}

/* 固定布局下窗口很窄时，按钮改为向左溢出而不是被 ellipsis 裁掉 */
.actions {
  overflow: visible;
}

/* 行高恒定：空闲(两个按钮)与下载中(进度行)强制等高并统一垂直居中。
   两者都是 inline 盒但基线规则不同——按钮取文字基线，inline-flex 取
   首个子元素的基线，切换瞬间行盒高度差几像素就是「抖一下」的根源 */
/* 准备中/解压中一行：动画与文字的间隔（垂直居中由 .actions > * 的
   align-items: center 提供） */
.loading-row {
  gap: 6px;
}

/* 下载中一行整体靠右：四个元素依次紧排（间距 6px），与按钮的右对齐
   保持同一基线，速度不会和取消图标被拉开 */
.dl-row {
  width: 100%;
  justify-content: flex-end;
  gap: 6px;
}

.dl-main {
  display: inline-flex;
  align-items: center;
  min-width: 0;
  gap: 0;
}

/* 环形进度：18px 圆环替代横向进度条，把宽度还给表格列 */
.ring-wrap {
  flex: none;
  width: 13px;
  height: 13px;
  margin-right: 6px;
}

.ring {
  width: 13px;
  height: 13px;
  transform: rotate(-90deg);
}

.ring circle {
  fill: none;
  stroke-width: 3;
}

.ring-bg {
  stroke: var(--border);
}

.ring-fill {
  stroke: var(--btn);
  stroke-linecap: round;
  transition: stroke-dashoffset 0.2s linear;
}

/* 百分比固定宽度，吸收 "9%→100%" 的位数变化，行内元素位置稳定 */
.dl-percent {
  width: 24px;
  margin-right: 6px;
  font-size: 11px;
  color: var(--text);
}

/* 操作列变窄后同步收紧按钮内边距：保证「已下载」这种三字按钮
   加「安装」也能完整放下，不被 ellipsis 吞掉 */
.actions .btn-sm {
  padding: 4px 8px;
}

/* 速度取自然宽度，和其它元素保持同样的 6px 间距；空间不足时省略 */
.dl-speed {
  flex: 0 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  text-align: left;
  font-size: 11px;
  color: var(--text2);
  white-space: nowrap;
}

/* 取消按钮弱化为纯图标：无边框、灰色，悬停变红 */
.btn-compact {
  border: none;
  background: transparent;
  padding: 0;
  color: var(--text2);
  font-size: 20px;
  line-height: 1;
  cursor: pointer;
}

.btn-compact:hover {
  color: var(--danger);
}

.page-header {
  display: flex;
  align-items: center;
  gap: 16px;
  margin-bottom: 16px;
}

h2 {
  font-size: 17px;
  font-weight: 600;
  margin-right: auto;
}

.spacer {
  flex: 1;
}

.registry-error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  background: rgba(217, 72, 72, 0.07);
  border: 1px solid rgba(217, 72, 72, 0.3);
  border-radius: var(--radius);
  padding: 10px 16px;
  margin-bottom: 14px;
  color: var(--danger);
  font-size: 12px;
  word-break: break-all;
  user-select: text;
}

.filters {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 16px;
  margin-bottom: 16px;
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 12px 16px;
}

.filter {
  display: flex;
  align-items: center;
  gap: 8px;
}

.w-vendor {
  min-width: 180px;
}

.w-major {
  min-width: 90px;
}

.w-archive {
  min-width: 90px;
}

.checkbox {
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
}

.state {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--panel);
  border: 1px dashed var(--border);
  border-radius: var(--radius);
  padding: 50px 0;
  text-align: center;
  color: var(--text-secondary);
}

.loading-text {
  margin-left: 8px;
}

.state.error {
  color: var(--danger);
  word-break: break-all;
  padding: 30px 40px;
  user-select: text;
}

/* 行高恒定：操作列所有直接子元素（按钮组 / 进度行 / 准备中·完成·
   失败等状态文本）统一 28px 等高、垂直居中。状态文本是行内 span，
   height 不生效，必须先转 inline-flex；否则「按钮 → 文字」切换的
   瞬间文字撑不起高度，整行会缩一下 */
.actions > * {
  display: inline-flex;
  align-items: center;
  height: 28px;
  vertical-align: middle;
  margin-right: 8px;
}

.actions > *:last-child {
  margin-right: 0;
}

.btn-sm {
  padding: 4px 12px;
  font-size: 12px;
}

.done {
  color: var(--success);
}

.failed {
  color: var(--danger);
}

.clickable {
  cursor: pointer;
  user-select: text;
}

.err-text {
  display: inline-block;
  max-width: 110px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  vertical-align: bottom;
  font-size: 11px;
}

.pill-jre {
  color: var(--accent);
  border-color: rgba(47, 111, 237, 0.35);
  background: rgba(47, 111, 237, 0.06);
}
</style>
