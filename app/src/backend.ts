import { invoke } from '@tauri-apps/api/core'

export type HealthState = 'ready' | 'idle' | 'degraded' | 'failed'
export interface BackendHealth { state: HealthState; message: string; last_success: string | null }
export interface AcquisitionStageHealth { stage: string; state: HealthState; message: string }
export type ItemCategory = 'frame' | 'weapon' | 'companion' | 'prime_part' | 'relic' | 'resource' | 'blueprint' | 'vehicle' | 'mod' | 'arcane'
export interface CollectionItem { id: string; name: string; category: ItemCategory; quantity: number; mastered: boolean; image_url?: string; platinum?: number; platinum_ceiling?: number; ducats?: number; rank?: number; max_rank?: number; equipped?: number; live: boolean; priceable: boolean; monthly_trades?: number }
/** Mastered and total for one equipment category, counted as the game's profile counts: an item mastered and since sold is still mastered. */
export interface MasteryCategoryTotal { category: ItemCategory; mastered: number; total: number }
/** What is left to master. `available` is false until an inventory has been read under Full access and the catalog has loaded. */
export interface MasteryChecklist { available: boolean; items: CollectionItem[]; totals: MasteryCategoryTotal[] }
/** How far the live pricing pass the player asked for has got. */
export interface PricingProgress { done: number; total: number }
export interface RewardCard { name: string; platinum: number; ducats: number; owned: number; mastery?: MasteryMark; confidence: number }
/** One slot of the set a Prime item is built from: the copies the recipe takes, the copies held, and whether this reward is the one that fills it. */
export interface SetPart { name: string; image: string | null; uses: number; held: number; this: boolean }
/** Absent for items mastery never touches or while marks are off; `unknown` still replaces the
 * ownership line, as a dash. `subject` names the consumer a mastered part is still wanted by. */
export type MasteryMark =
  | { state: 'mastered' }
  | { state: 'built'; rank: number; max_rank: number }
  | { state: 'in_foundry' }
  | { state: 'unmastered'; subject: string | null; parts: SetPart[]; missing: boolean; completes: boolean }
  | { state: 'unknown' }
export type LinkState = 'unlinked' | 'linked' | 'needs_relink'
export type CredentialBacking = 'keyring' | 'database'
export type Presence = 'online' | 'ingame' | 'invisible'
/** `status: null` is offline: no socket held. */
export interface PresenceView { status: Presence | null; wanted: Presence | null; auto: boolean }
export type OrderStatus =
  | { state: 'ok' }
  | { state: 'missing' }
  | { state: 'overshoot'; owned: number }
  | { state: 'unverifiable' }
export interface MarketOrder { id: string; item_id: string; kind: 'sell' | 'buy'; platinum: number; quantity: number; per_trade: number; rank?: number; subtype?: string; visible: boolean; updated_at?: number }
export interface ReconciledOrder { order: MarketOrder; name?: string; row_id?: string; status: OrderStatus }
export interface MarketAccount { link: LinkState; backing?: CredentialBacking; orders: ReconciledOrder[]; fetched_at?: string; listed_platinum: number; flagged: number; listable: string[]; presence: PresenceView }

export interface AppView {
  collection: {
    items: CollectionItem[]
    total_entries: number
    snapshot?: { observed_at: number; game_build: string; source: string } | null
    pricing?: PricingProgress | null
  }
  mastery: MasteryChecklist
  reward: { cards: RewardCard[]; best_value_index: number | null; best_ducat_index: number | null }
  market_account: MarketAccount
  health: {
    game_reader: BackendHealth
    log_monitor: BackendHealth
    capture: BackendHealth
    catalog: BackendHealth
    market: BackendHealth
    collection_prices: BackendHealth
    database: BackendHealth
    market_account: BackendHealth
    acquisition_stages: AcquisitionStageHealth[]
  }
}
export type AccessMode = 'companion' | 'overlay' | 'full'
export interface SetupStatus {
  setup_complete: boolean
  access_mode: AccessMode | null
  desktop_capture_action_available: boolean
}

/**
 * Copies of a part the recipe takes (`uses`) and copies held. The strip's fraction starts at two
 * uses: for a part needed once, the game's own owned badge beside the strip already shows the count.
 */
export interface KioskMastery { held: number; uses: number }
/** One grid tile's corner chip, kept when its price, its mastery or both resolve. */
export interface CellChip { col: number; row: number; name: string; platinum: number | null; mastery: KioskMastery | null }
/** One basket row's platinum value; the game already draws the row's ducats. */
export interface BasketChip { index: number; name: string; platinum: number | null }
/** One poller epoch's whole overlay payload. */
export interface KioskView {
  session: number
  epoch: number
  cells: CellChip[]
  basket: BasketChip[]
  total_plat: number
  scroll_dy: number
  /** `unavailable` is the preference on with no live inventory behind it; the overlay says so once. */
  mastery_status: 'off' | 'live' | 'unavailable'
}

export const getView = () => invoke<AppView>('get_view')
export const getKioskView = () => invoke<KioskView | null>('get_kiosk_view')
export const refreshInventory = () => invoke<AppView>('refresh_inventory')
export const refreshPrices = (ids: string[]) => invoke<AppView>('refresh_prices', { itemIds: ids })
export const loadFakeSession = () => invoke<AppView>('load_fake_session')
export interface CollectedReport { folder_path: string; report_text: string; ee_log_included: boolean }

export const collectReport = () => invoke<CollectedReport>('collect_report')
export const collectReportText = () => invoke<string>('collect_report_text')
/**
 * Setup status, waiting out a backend that has not finished starting.
 *
 * Tauri builds the windows before it runs the setup hook, so the webview can reach `invoke`
 * before the runtime is managed, and the first thing setup does is open SQLite, which on a cold
 * first run is slow enough to lose that race. One failure here is not "the backend is
 * unavailable", it is "the backend is still starting"; only a persistent one is worth telling the
 * player about. The retry belongs to the startup call site, which is the only call that races
 * Tauri's setup hook; periodic status polls pass one attempt.
 */
export async function getSetupStatus(attempts = 12, delayMs = 250): Promise<SetupStatus> {
  for (let attempt = 1; ; attempt++) {
    try {
      return await invoke<SetupStatus>('get_setup_status')
    } catch (error) {
      if (attempt >= attempts) throw error
      await new Promise(resolve => setTimeout(resolve, delayMs))
    }
  }
}
export const setAccessMode = (accessMode: AccessMode) => invoke<SetupStatus>('set_access_mode', { accessMode })
export const authorizeScreenCapture = () => invoke<SetupStatus>('authorize_screen_capture')

/** Overlay preferences the backend owns; the overlays never read browser storage for them. */
export interface Preferences { mastery_marks: boolean }
export const getPreferences = () => invoke<Preferences>('get_preferences')
export const setMasteryMarks = (enabled: boolean) => invoke<Preferences>('set_mastery_marks', { enabled })

export const marketStatus = () => invoke<AppView>('market_status')
export const marketSignIn = (email: string, password: string) => invoke<AppView>('market_sign_in', { email, password })
export const marketLinkToken = (token: string) => invoke<AppView>('market_link_token', { token })
export const marketSignOut = () => invoke<AppView>('market_sign_out')
export const refreshOrders = () => invoke<AppView>('refresh_orders')
export const removeOrder = (orderId: string) => invoke<AppView>('remove_order', { orderId })
export const setOrderQuantity = (orderId: string) => invoke<AppView>('set_order_quantity', { orderId })
export const setMarketPresence = (status: Presence | null, auto: boolean) =>
  invoke<AppView>('set_market_presence', { status, auto })
export const createOrder = (collectionId: string, platinum: number, quantity: number, visible: boolean) =>
  invoke<AppView>('create_order', { collectionId, platinum, quantity, visible })
export const updateOrder = (orderId: string, platinum: number, quantity: number) =>
  invoke<AppView>('update_order', { orderId, platinum, quantity })

export type InstallKind = 'appimage' | 'system_linux' | 'portable_win' | 'system_win' | 'unknown'
export interface VersionInfo { version: string; channel: string; kind: InstallKind; writable: boolean; updatable: boolean; manager: string | null; manager_command: string | null }
export interface UpdateSummary { version: string; current_version: string; notes: string | null; date: string | null; feed: string }
export interface CheckResult { kind: InstallKind; updatable: boolean; update: UpdateSummary | null }
export const getVersionInfo = () => invoke<VersionInfo>('get_version_info')
export const updateCheck = (feed: string) => invoke<CheckResult>('update_check', { feed })
export const updateDownloadAndInstall = (feed: string, expectedVersion: string) =>
  invoke<UpdateSummary>('update_download_and_install', { feed, expectedVersion })

export type RivenStatFormat = 'percent' | 'multiplier' | 'plain'
/** Values are at rank 8, as fractions (0.262 is 26.2%); scale by (rank + 1) / 9 for another rank. */
export interface RivenStat { tag: string; label: string; format: RivenStatFormat; curse: boolean; max_rank_value: number; max_rank_min: number; max_rank_max: number; roll_percent: number; grade: string; known: boolean }
export interface Riven { id: string; weapon: string; weapon_path: string; weapon_image: string | null; name: string; rank: number; max_rank: number; rerolls: number; mastery_req: number; polarity: string | null; drain: number; disposition: number; stats: RivenStat[] }
export interface RivensView { synced_unix: number | null; catalog_ready: boolean; rivens: Riven[]; unreadable: number }
export const getRivens = () => invoke<RivensView>('get_rivens')

export type SellerStatus = 'ingame' | 'online' | 'offline'
export interface RivenListing { id: string; price: number; auction: boolean; seller: string; status: SellerStatus; reputation: number; name: string; stats: Array<{ name: string; value: number; positive: boolean }>; mastery_req: number | null; rerolls: number | null; rank: number | null; polarity: string | null }
export interface RivenPrices { slug: string; cheapest: RivenListing[]; cheapest_ingame: RivenListing[]; listed: number }
/** `null` when warframe.market lists no rivens for the weapon. */
/** `opened`: the player opened one of this weapon's rivens, so fetch now and fresher. */
export const getRivenPrices = (weaponPath: string, opened = false) => invoke<RivenPrices | null>('get_riven_prices', { weaponPath, opened })
/** List one of the player's own rivens for direct sale at a fixed price. */
export const listRiven = (rivenId: string, platinum: number) => invoke<void>('list_riven', { rivenId, platinum })

export interface BookOrder { id: string; unit_price: number; platinum: number; per_trade: number; quantity: number; rank: number | null; user: string; status: SellerStatus; reputation: number }
/** The cheapest sellers (first) and best buyers (first) online right now, for one rank and refinement. */
export interface OrderBook { sell: BookOrder[]; buy: BookOrder[] }
export type BookTarget =
  | { kind: 'row'; collectionId: string }
  | { kind: 'order'; itemId: string; rank: number | null; subtype: string | null }
export const getOrderBook = (target: BookTarget) => invoke<OrderBook>('get_order_book', { target })

/** Percent chances and per-run averages are ordered Intact, Exceptional, Flawless, Radiant. */
export interface RelicReward { name: string; rarity: 'common' | 'uncommon' | 'rare'; platinum: number | null; ducats: number | null; chances: [number, number, number, number] }
export interface RelicValue { name: string; era: string; vaulted: boolean; image_name: string | null; held: [number, number, number, number]; platinum_per_run: [number, number, number, number]; ducats_per_run: [number, number, number, number]; refine_gain: number; radshare: number; unpriced: number; rewards: RelicReward[] }
export interface RelicsView { table_ready: boolean; prices_ready: boolean; prices_date: string | null; relics: RelicValue[] }
export const getRelics = () => invoke<RelicsView>('get_relics')

export interface ItemLevel { rank: number; max_rank: number; xp_left: number }
export interface MissingNode { name: string; junction: boolean; xp: number; normal: boolean; steel_path: boolean }
/** Only nodes that give mastery. Counts and XP are out of `total` and `max_xp`, normal and Steel Path alike. */
export interface PlanetProgress { planet: string; done: number; steel_done: number; total: number; xp: number; steel_xp: number; max_xp: number; missing: MissingNode[] }
export interface StarChartView { done: number; steel_done: number; total: number; xp: number; steel_xp: number; max_xp: number; planets: PlanetProgress[] }
export interface IntrinsicsView { railjack: Array<{ name: string; rank: number }>; drifter: Array<{ name: string; rank: number }>; xp: number; max_xp: number }
export interface MasteryProgressView { synced_unix: number | null; mastery_rank: number | null; items: Record<string, ItemLevel>; intrinsics: IntrinsicsView | null; star_chart: StarChartView | null; star_chart_error: string | null }
export const getMasteryProgress = () => invoke<MasteryProgressView>('get_mastery_progress')

export type ComponentRole = 'blueprint' | 'part' | 'item' | 'resource'
export interface Ingredient { path: string; name: string; needed: number; held: number }
/** A crafted part's own recipe: `needed` covers only the copies still to build from a blueprint. */
export interface PartRecipeStatus { built: number; credits: number; ingredients: Ingredient[] }
export interface ComponentStatus { path: string; name: string; role: ComponentRole; needed: number; held: number; image_name: string | null; tradable: boolean; recipe: PartRecipeStatus | null }
export type FoundryTab = 'warframe' | 'primary' | 'secondary' | 'melee' | 'companion' | 'archwing' | 'other'
export interface FoundryItem { path: string; name: string; tab: FoundryTab; prime: boolean; vaulted: boolean; image_name: string | null; mastery_req: number; credits: number; total_credits: number; owned: boolean; mastered: boolean; rank: number | null; max_rank: number; xp_per_rank: number; craftable: boolean; ready: boolean; missing_parts: number; missing_resources: number; components: ComponentStatus[]; total_resources: Ingredient[] }
/** `plat_to_finish`: missing parts at their sold price (null when one cannot be bought). `relic_odds`: chance held relics drop every missing part. */
export interface FoundryEntry extends FoundryItem { plat_to_finish: number | null; relic_odds: number | null }
export interface FoundryView { catalog_ready: boolean; holdings_known: boolean; part_recipes: boolean; items: FoundryEntry[] }
/** Chances are percent at Intact, Exceptional, Flawless, Radiant; 0 where the relic does not list it. */
export interface RelicOption { relic: string; chances: [number, number, number, number]; vaulted: boolean | null; held: number }
export interface ComponentSourcesView { path: string; name: string; market_name: string | null; platinum: number | null; relics: RelicOption[]; missions: Array<{ location: string; chance: number }> }
export const getFoundry = () => invoke<FoundryView>('get_foundry')
export const getFoundrySources = (itemPath: string) => invoke<ComponentSourcesView[]>('get_foundry_sources', { itemPath })

export type GuideLine = { kind: 'heading'; text: string } | { kind: 'text'; text: string }
/** `guide` is null when the wiki page has no how-to-get section, or there is no page. */
export type SpanKind = 'text' | 'quest' | 'resource' | 'vendor' | 'place' | 'number'
export interface GuidePoint { text: string; depth: number; heading: boolean; spans: Array<{ text: string; kind: SpanKind }> }
/** `points` is the guide condensed to short bullets; `guide` the wiki's own wording. */
export interface WikiGuideView { url: string; guide: GuideLine[] | null; points: GuidePoint[] | null }
export const getWikiGuide = (title: string) => invoke<WikiGuideView>('get_wiki_guide', { title })

export interface PartSeller { user: string; platinum: number; quantity: number; status: SellerStatus; reputation: number }
/** Sellers cheapest first, players in game ahead of those only online. */
export interface PartSellers { market_name: string; sellers: PartSeller[] }
/** Who sells a foundry part right now; null when warframe.market does not list it. */
export const getPartSellers = (partPath: string) => invoke<PartSellers | null>('get_part_sellers', { partPath })

export type VendorCurrency =
  | { kind: 'standing'; syndicate: string; name: string }
  | { kind: 'item'; path: string; name: string }
  | { kind: 'credits' }
export interface VendorPurchase { item_path: string; item: string; part: string | null; kind: 'frame_part' | 'weapon_part' | 'whole'; vendor: string; count: number; cost: number; credits: number; rank: number | null; rotating: boolean }
/** Everything missing that one currency buys; `held` is null when the last sync did not say. */
export interface CurrencyPlan { currency: VendorCurrency; held: number | null; cost: number; credits: number; frame_parts: number; weapon_parts: number; whole: number; vendors: string[]; purchases: VendorPurchase[] }
export interface VendorsView { ready: boolean; currencies: CurrencyPlan[] }
export const getVendorPlan = () => invoke<VendorsView>('get_vendor_plan')

export interface ArsenalSlot { name: string; kind: 'mod' | 'arcane' | 'riven'; rank: number; max_rank: number | null; riven: Riven | null }
/** A Helminth ability in a loadout, and the frame's own ability it replaces (slot is 1-based). */
export interface Helminth { ability: string; replaces: string | null; slot: number }
export interface ArsenalLoadout { name: string | null; slots: ArsenalSlot[]; helminth: Helminth | null }
export interface ArsenalItem { id: string; section: string; path: string; name: string; custom_name: string | null; image_name: string | null; rank: number | null; max_rank: number; forma: number; catalyst: boolean; exilus: boolean; arcane_slot: boolean; incarnon: boolean; gilded: boolean; shards: string[]; loadouts: ArsenalLoadout[]; has_riven: boolean }
export interface ArsenalView { synced_unix: number | null; seen_fields: string[]; items: ArsenalItem[] }
export const getArsenal = () => invoke<ArsenalView>('get_arsenal')

export interface CuratedBuild { name: string; item: string; kind: string; url: string; mods: Array<{ name: string; rank: number }>; arcanes: string[]; shards: Array<{ effect: string; color: string; tauforged: boolean }>; helminth: { ability: string; slot: number } | null; exilus: boolean; tags: Array<[string, string]>; description: string }
/** A featured Underframe build; `*_owned` line up with `mods` and `arcanes`. `exact` is false for a Prime or base version's build. */
export interface BuildView extends CuratedBuild { mods_owned: boolean[]; arcanes_owned: boolean[]; exact: boolean }
export const getBuilds = (itemName: string) => invoke<BuildView[]>('get_builds', { itemName })

export interface StatChoice { tag: string; label: string; recipe: string | null }
export interface PlanOptions { rollable: StatChoice[]; spliced: StatChoice[] }
export interface PlanStep { action: string; cycles: number; kuva: number; locked: boolean }
/** `cycles` per step is expected (1 / chance); 0 for an action that is not cycling. */
export interface RivenPlan { steps: PlanStep[]; cycles: number; kuva: number; splicer: boolean }
export const rivenPlanOptions = (rivenId: string) => invoke<PlanOptions>('riven_plan_options', { rivenId })
export const planRivenRolls = (rivenId: string, targets: string[], negative: boolean) => invoke<RivenPlan>('plan_riven_rolls', { rivenId, targets, negative })

export interface CycleStat { label: string; shown: string; curse: boolean; roll: number; grade: string; known: boolean }
export interface CycleCard { title: string; stats: CycleStat[] }
/** The cycle screen as last read: `rank` is null when it was assumed (riven not synced). */
/** What to do next on the cycle screen: which version to keep, then e.g. ["Lock Cold", "Roll for Heat"]. */
export interface CycleAdvice { keep: 'rolled' | 'current' | null; steps: string[]; done: boolean }
export interface CycleReading { weapon: string | null; rank: number | null; matched: boolean; current: CycleCard | null; rolled: CycleCard; goal: string | null; advice: CycleAdvice | null }
/** Point the overlay's advice at a target on one of your rivens; no targets clears it. */
export const setOverlayGoal = (rivenId: string, targets: string[], negative: boolean) => invoke<void>('set_overlay_goal', { rivenId, targets, negative })
export const setRivenWatch = (on: boolean) => invoke<boolean>('set_riven_watch', { on })
export interface WatchState { watching: boolean; problem: string | null }
export const rivenWatchState = () => invoke<WatchState>('riven_watch_state')
export const getRivenCycle = () => invoke<CycleReading | null>('get_riven_cycle')

export interface Arbitration { start: number; end: number; node: string; name: string; planet: string; mission: string; faction: string; tier: string | null }
export interface ArbysView { now: number; arbitrations: Arbitration[] }
export const getArbitrations = (hours: number) => invoke<ArbysView>('get_arbitrations', { hours })
