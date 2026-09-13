import React, { useMemo } from 'react';
import { Sparkles, AlertTriangle } from 'lucide-react';
import { CardImage } from './CardImage';

export interface DraftCard {
  grp_id: number;
  name: string;
  rarity?: string | null;
  color?: string | null;
  gih_wr?: number | null;
  gih_count?: number | null;
  alsa?: number | null;
  ata?: number | null;
  iwd?: number | null;
  grade?: string | null;
  low_sample: boolean;
}

export interface DraftStateView {
  is_active: boolean;
  event_name?: string | null;
  set_code?: string | null;
  api_format?: string | null;
  status?: 'awaiting_pick' | 'already_picked' | null;
  pack?: number | null;
  pick?: number | null;
  picked?: number | null;
  ratings_available: boolean;
  cards: DraftCard[];
  pool: { grp_id: number; name: string; colors?: string | null }[];
}

interface DraftHUDViewProps {
  palette?: any;
  draftState?: DraftStateView | null;
  onShowCard?: (card: { name: string; grp_id?: number }) => void;
}

// Grades come from the card's standing within its own set, so the colour scale
// is about relative standing rather than an absolute win rate.
const GRADE_STYLES: Record<string, string> = {
  'A+': 'bg-amber-950/60 text-amber-300 border-amber-500/50',
  A: 'bg-amber-950/50 text-amber-300/90 border-amber-500/40',
  'B+': 'bg-emerald-950/50 text-emerald-300 border-emerald-500/40',
  B: 'bg-emerald-950/40 text-emerald-300/80 border-emerald-500/30',
  'C+': 'bg-sky-950/40 text-sky-300/90 border-sky-500/30',
  C: 'bg-neutral-900/60 text-neutral-300 border-white/15',
  'C-': 'bg-neutral-900/60 text-neutral-400 border-white/10',
  D: 'bg-rose-950/40 text-rose-300/80 border-rose-500/30',
  F: 'bg-rose-950/60 text-rose-300 border-rose-500/40',
};

function pct(value?: number | null): string {
  if (value === null || value === undefined) return '—';
  return `${(value * 100).toFixed(1)}%`;
}

function signedPct(value?: number | null): string {
  if (value === null || value === undefined) return '—';
  const p = value * 100;
  return `${p >= 0 ? '+' : ''}${p.toFixed(1)}pp`;
}

export const DraftHUDView: React.FC<DraftHUDViewProps> = ({ palette, draftState, onShowCard }) => {
  const accentColor = palette?.accent || '#A855F7';

  const resolved = draftState?.status === 'already_picked';
  const cards = draftState?.cards || [];

  const poolCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const card of draftState?.pool || []) {
      for (const c of (card.colors || '').split('')) {
        if ('WUBRG'.includes(c)) counts.set(c, (counts.get(c) || 0) + 1);
      }
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]);
  }, [draftState?.pool]);

  if (!draftState || (!draftState.is_active && cards.length === 0)) {
    return (
      <div className="flex flex-col items-center justify-center h-full text-center gap-3 px-6">
        <Sparkles className="w-8 h-8 text-neutral-600" />
        <span className="text-sm font-sans font-bold uppercase tracking-wider text-neutral-400">
          No draft in progress
        </span>
        <p className="text-xs font-sans text-neutral-500 max-w-md leading-relaxed">
          Join a draft in MTG Arena and this view fills in as each pack is dealt. Detailed Logs
          (Plugin Support) must be enabled in Arena, otherwise packs never reach the log.
        </p>
      </div>
    );
  }

  return (
    <div className="flex flex-col space-y-2 min-h-0 h-full">
      {/* Header: where we are in the draft */}
      <div className="flex items-center justify-between shrink-0 pb-1 border-b border-white/10">
        <div className="flex items-center gap-2 min-w-0">
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{
              backgroundColor: resolved ? '#a3a3a3' : accentColor,
              boxShadow: resolved ? 'none' : `0 0 6px ${accentColor}`,
            }}
          />
          <span
            className="text-xs font-sans uppercase font-bold tracking-wider shrink-0"
            style={{ color: resolved ? '#a3a3a3' : accentColor }}
          >
            Pack {draftState.pack ?? '?'} · Pick {draftState.pick ?? '?'}
          </span>
          <span className="text-xs font-sans font-bold uppercase tracking-wide text-white truncate">
            {draftState.set_code || '—'}
          </span>
        </div>
        <span className="text-[11px] font-mono tabular-nums text-neutral-400 shrink-0 ml-2">
          {draftState.api_format || ''} · {draftState.pool.length} picked
        </span>
      </div>

      {/* A pack reconstructed after the pick is review material, not advice. */}
      {resolved && (
        <div className="flex items-center gap-2 px-2.5 py-1.5 border border-amber-500/30 bg-amber-950/30 shrink-0">
          <AlertTriangle className="w-3.5 h-3.5 text-amber-400 shrink-0" />
          <span className="text-[11px] font-sans text-amber-200/90">
            This pack is already resolved — showing what was taken, not a recommendation.
          </span>
        </div>
      )}

      {!draftState.ratings_available && (
        <div className="flex items-center gap-2 px-2.5 py-1.5 border border-sky-500/30 bg-sky-950/30 shrink-0">
          <span className="text-[11px] font-sans text-sky-200/90">
            Fetching 17Lands ratings for {draftState.set_code}…
          </span>
        </div>
      )}

      <div className="flex gap-3 min-h-0 flex-1">
        {/* The pack, best first */}
        <div className={`flex-1 overflow-y-auto min-h-0 ${resolved ? 'opacity-60' : ''}`}>
          {cards.map((card) => {
            const isPicked = draftState.picked === card.grp_id;
            return (
              <div
                key={card.grp_id}
                className={`flex items-center gap-2.5 py-1.5 px-2 border-b border-white/[0.04] hover:bg-white/[0.02] transition-colors ${
                  isPicked ? 'bg-emerald-950/20' : ''
                }`}
              >
                <div className="w-[68px] h-[50px] border border-white/10 overflow-hidden bg-neutral-900 shrink-0">
                  <CardImage
                    name={card.name}
                    version="art_crop"
                    className="w-full h-full object-cover"
                    alt={card.name}
                  />
                </div>

                <div
                  className={`w-9 h-7 flex items-center justify-center border text-xs font-mono font-bold shrink-0 ${
                    card.grade ? GRADE_STYLES[card.grade] || GRADE_STYLES.C : 'bg-neutral-900/50 text-neutral-600 border-white/10'
                  }`}
                  title={
                    card.grade
                      ? 'Graded against every card in this set with a published 17Lands win rate'
                      : '17Lands has not published a win rate for this card yet'
                  }
                >
                  {card.grade || '·'}
                </div>

                <div className="flex-1 min-w-0">
                  <button
                    onClick={() => onShowCard?.({ name: card.name, grp_id: card.grp_id })}
                    className="truncate font-sans font-medium text-neutral-100 hover:text-white hover:underline cursor-pointer transition-colors text-xs block text-left w-full"
                  >
                    {card.name}
                    {isPicked && (
                      <span className="ml-1.5 text-[9.5px] font-mono uppercase text-emerald-400">taken</span>
                    )}
                  </button>
                  <div className="text-[10px] font-mono text-neutral-500 truncate">
                    {card.rarity || '—'}
                    {card.alsa != null && ` · ALSA ${card.alsa.toFixed(1)}`}
                    {card.iwd != null && ` · IWD ${signedPct(card.iwd)}`}
                    {card.gih_count != null && ` · n=${card.gih_count}`}
                  </div>
                </div>

                <div className="text-right shrink-0">
                  {card.low_sample ? (
                    <span className="text-[10px] font-mono text-neutral-500 italic">low n</span>
                  ) : (
                    <>
                      <div className="text-xs font-mono font-bold tabular-nums text-white">
                        {pct(card.gih_wr)}
                      </div>
                      <div className="text-[9px] font-mono uppercase text-neutral-500 tracking-wide">GIH</div>
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>

        {/* Pool so far */}
        <div className="w-[190px] shrink-0 border-l border-white/10 pl-2.5 overflow-y-auto min-h-0">
          <div className="flex items-center justify-between mb-1.5">
            <span className="text-[10px] font-sans uppercase font-bold tracking-wider text-neutral-400">
              Pool
            </span>
            {poolCounts.length > 0 && (
              <span className="text-[10px] font-mono text-neutral-500">
                {poolCounts.map(([c, n]) => `${n}${c}`).join(' ')}
              </span>
            )}
          </div>
          {draftState.pool.length === 0 ? (
            <span className="text-[11px] font-sans text-neutral-600 italic">Nothing picked yet</span>
          ) : (
            draftState.pool
              .slice()
              .reverse()
              .map((card, idx) => (
                <button
                  key={`${card.grp_id}-${idx}`}
                  onClick={() => onShowCard?.({ name: card.name, grp_id: card.grp_id })}
                  className="block w-full text-left truncate text-[11px] font-sans text-neutral-300 hover:text-white hover:underline py-0.5"
                >
                  {card.name}
                </button>
              ))
          )}
        </div>
      </div>
    </div>
  );
};

export default DraftHUDView;
