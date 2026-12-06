import type {
  FileCategory,
  MissingToolBehavior,
  RadialAction,
  SubAction,
} from "../../types/converter";
import { TEXTS, type ResolvedLang } from "../../utils/i18n";

export const VIEWPORT_SIZE = 560;
export const CENTER = VIEWPORT_SIZE / 2; // 280
export const HUB_RADIUS = 50;
export const INNER_RADIUS = 62;
export const OUTER_RADIUS = 152;
export const SUB_INNER_RADIUS = 162;
export const SUB_OUTER_RADIUS = 240;

export const CATEGORY_ACCENTS: Record<FileCategory, string> = {
  image: "#38BDF8",
  video: "#A855F7",
  audio: "#10B981",
  document: "#F43F5E",
  archive: "#F59E0B",
  data: "#6366F1",
  ebook: "#EC4899",
  office: "#3B82F6",
  folder: "#FBBF24",
  mixed: "#38BDF8",
  unknown: "#94A3B8",
};

export interface WheelSubSlice {
  key: string;
  id: string;
  label: string;
  targetExt?: string | null;
  options?: Record<string, unknown> | null;
  requiresTool?: string | null;
  available: boolean;
  hint?: string | null;
  converterId: string;
  actionId: string;
  icon?: string;
  startAngle: number;
  endAngle: number;
  midAngle: number;
  labelX: number;
  labelY: number;
  path: string;
}

export interface WheelInnerSlice {
  key: string;
  id: string;
  label: string;
  icon: string;
  targetExt?: string | null;
  category: FileCategory;
  converterId: string;
  isPrimary: boolean;
  requiresTool?: string | null;
  available: boolean;
  hint?: string | null;
  isOverflow: boolean;
  subActions: WheelSubSlice[];
  startAngle: number;
  endAngle: number;
  midAngle: number;
  labelX: number;
  labelY: number;
  chevronX: number;
  chevronY: number;
  path: string;
}

export function polarToCartesian(
  cx: number,
  cy: number,
  radius: number,
  angleRad: number
): { x: number; y: number } {
  return {
    x: cx + radius * Math.cos(angleRad),
    y: cy + radius * Math.sin(angleRad),
  };
}

/**
 * Normalizes an angle to `[0, 2 * Math.PI)`.
 */
export function normalizeAngle(angle: number): number {
  const twoPi = Math.PI * 2;
  return ((angle % twoPi) + twoPi) % twoPi;
}

/**
 * Checks whether `angle` lies within `[startAngle, endAngle]` modulo 2*PI.
 */
export function isAngleInRange(
  angle: number,
  startAngle: number,
  endAngle: number
): boolean {
  const span = endAngle - startAngle;
  if (span >= Math.PI * 2 - 1e-4) return true;
  const diff = normalizeAngle(angle - startAngle);
  return diff <= span;
}

/**
 * Generates a precision-machined SVG path for a rounded annular sector.
 */
export function describeAnnularSector(
  cx: number,
  cy: number,
  rIn: number,
  rOut: number,
  startAngle: number,
  endAngle: number,
  cornerRadius = 7
): string {
  const span = endAngle - startAngle;
  const radialDepth = rOut - rIn;
  const maxCornerForSpan = (span * rIn) / 2.6;
  const cr = Math.max(
    1,
    Math.min(cornerRadius, radialDepth / 3, maxCornerForSpan)
  );

  const dThetaOut = cr / rOut;
  const dThetaIn = cr / rIn;

  const pOutStart = polarToCartesian(cx, cy, rOut, startAngle + dThetaOut);
  const pOutEnd = polarToCartesian(cx, cy, rOut, endAngle - dThetaOut);
  const cOutEnd = polarToCartesian(cx, cy, rOut, endAngle);
  const pSideOutEnd = polarToCartesian(cx, cy, rOut - cr, endAngle);

  const pSideInEnd = polarToCartesian(cx, cy, rIn + cr, endAngle);
  const cInEnd = polarToCartesian(cx, cy, rIn, endAngle);
  const pInEnd = polarToCartesian(cx, cy, rIn, endAngle - dThetaIn);

  const pInStart = polarToCartesian(cx, cy, rIn, startAngle + dThetaIn);
  const cInStart = polarToCartesian(cx, cy, rIn, startAngle);
  const pSideInStart = polarToCartesian(cx, cy, rIn + cr, startAngle);

  const pSideOutStart = polarToCartesian(cx, cy, rOut - cr, startAngle);
  const cOutStart = polarToCartesian(cx, cy, rOut, startAngle);

  const outerLarge = endAngle - dThetaOut - (startAngle + dThetaOut) > Math.PI ? 1 : 0;
  const innerLarge = endAngle - dThetaIn - (startAngle + dThetaIn) > Math.PI ? 1 : 0;

  return [
    `M ${pOutStart.x.toFixed(2)} ${pOutStart.y.toFixed(2)}`,
    `A ${rOut} ${rOut} 0 ${outerLarge} 1 ${pOutEnd.x.toFixed(2)} ${pOutEnd.y.toFixed(2)}`,
    `Q ${cOutEnd.x.toFixed(2)} ${cOutEnd.y.toFixed(2)} ${pSideOutEnd.x.toFixed(2)} ${pSideOutEnd.y.toFixed(2)}`,
    `L ${pSideInEnd.x.toFixed(2)} ${pSideInEnd.y.toFixed(2)}`,
    `Q ${cInEnd.x.toFixed(2)} ${cInEnd.y.toFixed(2)} ${pInEnd.x.toFixed(2)} ${pInEnd.y.toFixed(2)}`,
    `A ${rIn} ${rIn} 0 ${innerLarge} 0 ${pInStart.x.toFixed(2)} ${pInStart.y.toFixed(2)}`,
    `Q ${cInStart.x.toFixed(2)} ${cInStart.y.toFixed(2)} ${pSideInStart.x.toFixed(2)} ${pSideInStart.y.toFixed(2)}`,
    `L ${pSideOutStart.x.toFixed(2)} ${pSideOutStart.y.toFixed(2)}`,
    `Q ${cOutStart.x.toFixed(2)} ${cOutStart.y.toFixed(2)} ${pOutStart.x.toFixed(2)} ${pOutStart.y.toFixed(2)}`,
    "Z",
  ].join(" ");
}

function filterActionsForBehavior(
  actions: RadialAction[],
  behavior: MissingToolBehavior
): RadialAction[] {
  if (behavior !== "hide") {
    return actions;
  }

  return actions
    .filter((action) => action.available)
    .map((action) => ({
      ...action,
      subActions: action.subActions.filter((sub) => sub.available),
    }))
    .filter(
      (action) =>
        action.subActions.length > 0 || Boolean(action.targetExt) || action.isPrimary
    );
}

function buildSubSliceList(
  parentKey: string,
  parentAction: RadialAction,
  subItems: Array<{
    sub: SubAction;
    converterId: string;
    actionId: string;
    icon?: string;
  }>,
  parentMidAngle: number
): WheelSubSlice[] {
  const count = subItems.length;
  if (count === 0) return [];

  const maxTotalSpan = (224 * Math.PI) / 180;
  const preferredStep = (34 * Math.PI) / 180;
  const step = Math.min(preferredStep, maxTotalSpan / count);
  const totalSpan = step * count;
  const gapRad = count > 1 ? Math.min(0.036, step * 0.14) : 0.03;
  const startBase = parentMidAngle - totalSpan / 2;
  const midR = (SUB_INNER_RADIUS + SUB_OUTER_RADIUS) / 2;

  return subItems.map((entry, idx) => {
    const startAngle = startBase + idx * step + gapRad / 2;
    const endAngle = startBase + (idx + 1) * step - gapRad / 2;
    const midAngle = (startAngle + endAngle) / 2;
    const labelPos = polarToCartesian(CENTER, CENTER, midR, midAngle);

    return {
      key: `${parentKey}::${entry.sub.id}::${idx}`,
      id: entry.sub.id,
      label: entry.sub.label,
      targetExt: entry.sub.targetExt,
      options: entry.sub.options,
      requiresTool: entry.sub.requiresTool,
      available: entry.sub.available,
      hint: entry.sub.hint,
      converterId: entry.converterId,
      actionId: entry.actionId,
      icon: entry.icon ?? parentAction.icon,
      startAngle,
      endAngle,
      midAngle,
      labelX: labelPos.x,
      labelY: labelPos.y,
      path: describeAnnularSector(
        CENTER,
        CENTER,
        SUB_INNER_RADIUS,
        SUB_OUTER_RADIUS,
        startAngle,
        endAngle,
        6
      ),
    };
  });
}

export function buildWheelSlices(
  rawActions: RadialAction[],
  missingToolBehavior: MissingToolBehavior,
  lang: ResolvedLang = "tr"
): WheelInnerSlice[] {
  const filtered = filterActionsForBehavior(rawActions, missingToolBehavior);
  if (filtered.length === 0) return [];

  const MAX_INNER = 8;
  interface InternalSlot {
    action: RadialAction;
    isOverflow: boolean;
    subEntries: Array<{
      sub: SubAction;
      converterId: string;
      actionId: string;
      icon?: string;
    }>;
  }

  let slots: InternalSlot[];
  if (filtered.length > MAX_INNER) {
    const head = filtered.slice(0, MAX_INNER - 1);
    const tail = filtered.slice(MAX_INNER - 1);

    slots = head.map((action) => ({
      action,
      isOverflow: false,
      subEntries: action.subActions.map((sub) => ({
        sub,
        converterId: action.converterId,
        actionId: sub.id,
        icon: action.icon,
      })),
    }));

    const overflowSubEntries: InternalSlot["subEntries"] = [];
    for (const extra of tail) {
      if (extra.subActions.length > 0 && !extra.targetExt) {
        for (const sub of extra.subActions) {
          overflowSubEntries.push({
            sub: {
              ...sub,
              label: `${extra.label}: ${sub.label}`,
            },
            converterId: extra.converterId,
            actionId: sub.id,
            icon: extra.icon,
          });
        }
      } else {
        overflowSubEntries.push({
          sub: {
            id: extra.id,
            label: extra.label,
            targetExt: extra.targetExt,
            options: null,
            requiresTool: extra.requiresTool,
            available: extra.available,
            hint: extra.hint,
          },
          converterId: extra.converterId,
          actionId: extra.id,
          icon: extra.icon,
        });
      }
    }

    const overflowAction: RadialAction = {
      id: "__overflow__",
      label: TEXTS[lang].moreLabel,
      icon: "more",
      targetExt: null,
      category: filtered[0]?.category ?? "unknown",
      converterId: "__overflow__",
      isPrimary: false,
      requiresTool: null,
      available: overflowSubEntries.some((item) => item.sub.available),
      hint: TEXTS[lang].moreHint,
      subActions: overflowSubEntries.map((e) => e.sub),
    };

    slots.push({
      action: overflowAction,
      isOverflow: true,
      subEntries: overflowSubEntries,
    });
  } else {
    slots = filtered.map((action) => ({
      action,
      isOverflow: false,
      subEntries: action.subActions.map((sub) => ({
        sub,
        converterId: action.converterId,
        actionId: sub.id,
        icon: action.icon,
      })),
    }));
  }

  const count = slots.length;
  const fullCircle = Math.PI * 2;
  const step = fullCircle / count;
  // Center slice 0 straight up (-PI / 2)
  const startOffset = -Math.PI / 2 - step / 2;
  const gapRad = count === 1 ? 0.06 : Math.min(0.055, step * 0.085);
  const midR = (INNER_RADIUS + OUTER_RADIUS) / 2;
  const chevronR = OUTER_RADIUS - 12;

  return slots.map((slot, idx) => {
    const startAngle = startOffset + idx * step + gapRad / 2;
    const endAngle = startOffset + (idx + 1) * step - gapRad / 2;
    const midAngle = (startAngle + endAngle) / 2;
    const labelPos = polarToCartesian(CENTER, CENTER, midR - 2, midAngle);
    const chevronPos = polarToCartesian(CENTER, CENTER, chevronR, midAngle);
    const key = `${slot.action.converterId}:${slot.action.id}:${idx}`;

    return {
      key,
      id: slot.action.id,
      label: slot.action.label,
      icon: slot.action.icon,
      targetExt: slot.action.targetExt,
      category: slot.action.category,
      converterId: slot.action.converterId,
      isPrimary: slot.action.isPrimary,
      requiresTool: slot.action.requiresTool,
      available: slot.action.available,
      hint: slot.action.hint,
      isOverflow: slot.isOverflow,
      subActions: buildSubSliceList(key, slot.action, slot.subEntries, midAngle),
      startAngle,
      endAngle,
      midAngle,
      labelX: labelPos.x,
      labelY: labelPos.y,
      chevronX: chevronPos.x,
      chevronY: chevronPos.y,
      path: describeAnnularSector(
        CENTER,
        CENTER,
        INNER_RADIUS,
        OUTER_RADIUS,
        startAngle,
        endAngle,
        8
      ),
    };
  });
}

export type WheelHitResult =
  | { zone: "hub" }
  | { zone: "backdrop" }
  | { zone: "gap" }
  | { zone: "inner"; slice: WheelInnerSlice }
  | { zone: "sub"; subSlice: WheelSubSlice; parentSlice: WheelInnerSlice };

export function hitTestWheel(
  x: number,
  y: number,
  slices: WheelInnerSlice[],
  activeParent: WheelInnerSlice | null
): WheelHitResult {
  const dx = x - CENTER;
  const dy = y - CENTER;
  const dist = Math.hypot(dx, dy);

  if (dist <= HUB_RADIUS) {
    return { zone: "hub" };
  }

  const angle = Math.atan2(dy, dx);

  if (dist >= INNER_RADIUS - 2 && dist <= OUTER_RADIUS + 4) {
    for (const slice of slices) {
      if (isAngleInRange(angle, slice.startAngle, slice.endAngle)) {
        return { zone: "inner", slice };
      }
    }
    return { zone: "gap" };
  }

  if (activeParent && dist > OUTER_RADIUS + 4 && dist <= SUB_OUTER_RADIUS + 6) {
    // Allow crossing the 10px radial gap cleanly while keeping active parent
    if (dist < SUB_INNER_RADIUS) {
      return { zone: "gap" };
    }
    for (const subSlice of activeParent.subActions) {
      if (isAngleInRange(angle, subSlice.startAngle, subSlice.endAngle)) {
        return { zone: "sub", subSlice, parentSlice: activeParent };
      }
    }
    return { zone: "backdrop" };
  }

  return { zone: "backdrop" };
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(
    units.length - 1,
    Math.floor(Math.log(bytes) / Math.log(1024))
  );
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}
