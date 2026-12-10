// The website the guest pages live on, and the rooms hub they use unless a link names another.
import type { RoomsSource } from "../lib/room/hubRooms";

/** The PS4Upload rooms hub (engine/crates/ps4upload-hub). */
export const DEFAULT_HUB = "ps4hub.phantomptr.com";
/** The website: https://ps4upload.phantomptr.com (its /join/, /pad/ and /rooms/ pages). */
export const SITE = "https://ps4upload.phantomptr.com";

/** The hub the website's pages ask. */
export const SITE_HUB_SOURCE: RoomsSource = { base: `https://${DEFAULT_HUB}`, viaEngine: false };
