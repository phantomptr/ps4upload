// Where people can support PS4Upload and find the project: one place for the About and Thanks
// screens. The crypto addresses are the owner's own wallet, the same as the README's Support table
// (support.test.ts checks that they match it character for character).

export const KOFI_URL = "https://ko-fi.com/B0B81S0WUA";
export const DISCORD_URL = "https://discord.gg/fzK3xddtrM";
export const X_URL = "https://x.com/phantomptr";
/** The author on X, the same in every language. */
export const X_HANDLE = "@phantomptr";
export const GITHUB_URL = "https://github.com/phantomptr/ps4upload";
/** The website (GitHub Pages, site/). */
export const SITE_URL = "https://ps4upload.phantomptr.com";

export interface CryptoAddress {
  /** Ticker, the same in every language. */
  coin: string;
  /** The one network to send it on. */
  network: string;
  address: string;
  /** XRP: a personal wallet, so no destination tag. */
  noTag?: boolean;
}

export const CRYPTO: readonly CryptoAddress[] = [
  { coin: "BTC", network: "Bitcoin", address: "bc1q36gxkvd3wfxy9azm8hft3rru9m6m9hjvn7u20n" },
  { coin: "ETH", network: "Ethereum", address: "0x2e787654db543B69FB011E16995C274dFAfc2286" },
  { coin: "SOL", network: "Solana", address: "G1q5XCCn3mePYpcx7uY17CwDsUaAZTcty56huUDvVqjG" },
  { coin: "XRP", network: "XRP Ledger", address: "rEVq3si3sm9NuWNuZiUZFKsUtwC3w9SrjR", noTag: true },
];
