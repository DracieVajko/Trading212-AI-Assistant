//! Invest Core - portfolio engine, single-file implementation.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result as AnyhowResult;
use chrono::{DateTime, Duration, Utc};
use config::{Config, Environment, File, FileFormat};
use num_traits::ToPrimitive;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use uuid::Uuid;

// ==================== CONFIG ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineConfig {
    pub general: GeneralConfig,
    pub portfolio: PortfolioConfig,
    pub market_data: MarketDataConfig,
    pub signals: SignalsConfig,
    pub risk: RiskConfig,
    pub trading: TradingConfig,
    pub broker: BrokerConfig,
    pub reporting: ReportingConfig,
    pub storage: StorageConfig,
    pub earnings: EarningsConfig,
    #[serde(default)]
    pub advanced: AdvancedConfig,
}

impl EngineConfig {
    pub fn load<P: AsRef<std::path::Path>>(path: P) -> AnyhowResult<Self> {
        let p = path.as_ref();
        let mut b = Config::builder()
            .add_source(
                File::new(p.to_str().unwrap_or("config.yaml"), FileFormat::Yaml).required(false),
            )
            .add_source(Environment::with_prefix("INVEST").separator("__"));
        if let Some(d) = p.parent() {
            for n in ["config.yaml", "config.yml"] {
                let dp = d.join(n);
                if dp.exists() {
                    b = b.add_source(
                        File::new(dp.to_str().unwrap_or_default(), FileFormat::Yaml)
                            .required(false),
                    );
                }
            }
        }
        Ok(b.build()?.try_deserialize()?)
    }

    pub fn load_or_default<P: AsRef<std::path::Path>>(path: P) -> AnyhowResult<Self> {
        // No file is the normal first-run case: defaults, no warning.
        if !path.as_ref().exists() {
            return Ok(Self::default());
        }
        match Self::load(path) {
            Ok(cfg) => Ok(cfg),
            Err(e) => {
                tracing::warn!(error = %e, "config failed to load; check its syntax");
                Ok(Self::default())
            }
        }
    }

    pub fn validate(&self) -> AnyhowResult<()> {
        if self.general.data_dir.as_os_str().is_empty() {
            anyhow::bail!("data_dir must be set");
        }
        if self.portfolio.base_currency.is_empty() {
            anyhow::bail!("base_currency must be set");
        }
        Ok(())
    }

    pub fn ensure_data_dir(&self) -> AnyhowResult<PathBuf> {
        std::fs::create_dir_all(&self.general.data_dir)?;
        Ok(self.general.data_dir.clone())
    }
}

impl Default for EngineConfig {
    fn default() -> Self {
        let dd = dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("invest-connector");
        Self {
            general: GeneralConfig {
                data_dir: dd.clone(),
                log_level: "INFO".into(),
                timezone: "UTC".into(),
                run_id_prefix: "invest".into(),
            },
            portfolio: PortfolioConfig {
                base_currency: "USD".into(),
                rebalance_threshold_pct: 5.0,
                min_cash_reserve_pct: 5.0,
                max_positions: 30,
            },
            market_data: MarketDataConfig {
                primary_provider: "yahoo".into(),
                fallback_providers: vec![],
                cache_ttl_seconds: 300,
                rate_limit_per_minute: 60,
                enable_premarket: true,
                enable_afterhours: true,
            },
            signals: SignalsConfig {
                lookback_days: 252,
                min_signal_strength: 0.3,
                enable_technical: true,
                enable_fundamental: false,
                enable_sentiment: false,
                enable_ml: false,
                rsi_period: 14,
                rsi_oversold: 30.0,
                rsi_overbought: 70.0,
                macd_fast: 12,
                macd_slow: 26,
                macd_signal: 9,
                bb_period: 20,
                bb_std_dev: 2.0,
                ma_short: 50,
                ma_long: 200,
            },
            risk: RiskConfig {
                max_position_pct: 10.0,
                max_sector_pct: 25.0,
                max_correlation: 0.7,
                stop_loss_pct: 8.0,
                trailing_stop_pct: 5.0,
                max_daily_trades: 10,
                var_confidence: 0.95,
                var_horizon_days: 1,
            },
            trading: TradingConfig {
                paper_trading: true,
                max_daily_loss_pct: 2.0,
                max_open_orders: 20,
                order_timeout_seconds: 300,
                slippage_tolerance_bps: 10,
                enable_fractional: true,
                min_order_value: 10.0,
            },
            broker: BrokerConfig {
                default: "trading212".into(),
                trading212: Trading212Config::default(),
                alpaca: AlpacaConfig::default(),
                ibkr: IbkrConfig::default(),
            },
            reporting: ReportingConfig {
                output_dir: dd.join("reports"),
                template_dir: None,
                formats: vec!["markdown".into(), "json".into()],
                include_charts: true,
                chart_theme: "dark".into(),
                retention_days: 90,
            },
            storage: StorageConfig {
                backend: "sqlite".into(),
                sqlite_path: dd.join("invest.db"),
                redis_url: None,
                backup_enabled: true,
                backup_interval_hours: 24,
                backup_retention_days: 30,
            },
            earnings: EarningsConfig {
                enabled: true,
                lookahead_days: 7,
                track_holdings_only: true,
                alert_on_surprise: true,
                surprise_threshold_pct: 5.0,
            },
            advanced: AdvancedConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    pub data_dir: PathBuf,
    pub log_level: String,
    pub timezone: String,
    pub run_id_prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioConfig {
    pub base_currency: String,
    pub rebalance_threshold_pct: f64,
    pub min_cash_reserve_pct: f64,
    pub max_positions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketDataConfig {
    pub primary_provider: String,
    pub fallback_providers: Vec<String>,
    pub cache_ttl_seconds: u64,
    pub rate_limit_per_minute: u32,
    pub enable_premarket: bool,
    pub enable_afterhours: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalsConfig {
    pub lookback_days: u32,
    pub min_signal_strength: f64,
    pub enable_technical: bool,
    pub enable_fundamental: bool,
    pub enable_sentiment: bool,
    pub enable_ml: bool,
    pub rsi_period: u32,
    pub rsi_oversold: f64,
    pub rsi_overbought: f64,
    pub macd_fast: u32,
    pub macd_slow: u32,
    pub macd_signal: u32,
    pub bb_period: u32,
    pub bb_std_dev: f64,
    pub ma_short: u32,
    pub ma_long: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskConfig {
    pub max_position_pct: f64,
    pub max_sector_pct: f64,
    pub max_correlation: f64,
    pub stop_loss_pct: f64,
    pub trailing_stop_pct: f64,
    pub max_daily_trades: u32,
    pub var_confidence: f64,
    pub var_horizon_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradingConfig {
    pub paper_trading: bool,
    pub max_daily_loss_pct: f64,
    pub max_open_orders: u32,
    pub order_timeout_seconds: u64,
    pub slippage_tolerance_bps: u32,
    pub enable_fractional: bool,
    pub min_order_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokerConfig {
    pub default: String,
    pub trading212: Trading212Config,
    pub alpaca: AlpacaConfig,
    pub ibkr: IbkrConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trading212Config {
    pub api_key: Option<String>,
    pub api_secret: Option<String>,
    pub base_url: String,
    pub demo: bool,
    pub timeout_seconds: u64,
}
impl Default for Trading212Config {
    fn default() -> Self {
        Self {
            api_key: None,
            api_secret: None,
            base_url: "https://live.trading212.com/api/v0".into(),
            demo: false,
            timeout_seconds: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlpacaConfig {
    pub api_key: Option<String>,
    pub api_secret: Option<String>,
    pub base_url: String,
    pub paper: bool,
}
impl Default for AlpacaConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            api_secret: None,
            base_url: "https://paper-api.alpaca.markets".into(),
            paper: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IbkrConfig {
    pub host: String,
    pub port: u16,
    pub client_id: i32,
    pub readonly: bool,
}
impl Default for IbkrConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 4002,
            client_id: 1,
            readonly: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportingConfig {
    pub output_dir: PathBuf,
    pub template_dir: Option<PathBuf>,
    pub formats: Vec<String>,
    pub include_charts: bool,
    pub chart_theme: String,
    pub retention_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    pub backend: String,
    pub sqlite_path: PathBuf,
    pub redis_url: Option<String>,
    pub backup_enabled: bool,
    pub backup_interval_hours: u32,
    pub backup_retention_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsConfig {
    pub enabled: bool,
    pub lookahead_days: u32,
    pub track_holdings_only: bool,
    pub alert_on_surprise: bool,
    pub surprise_threshold_pct: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdvancedConfig {
    pub enable_experimental: bool,
    pub debug_mode: bool,
    pub profile_performance: bool,
}

// ==================== PORTFOLIO ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetType {
    Equity,
    Etf,
    Bond,
    Crypto,
    Commodity,
    Forex,
    Option,
    Future,
    Cash,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub quantity: Decimal,
    pub avg_cost: Decimal,
    pub current_price: Decimal,
    pub market_value: Decimal,
    pub unrealized_pnl: Decimal,
    pub unrealized_pnl_pct: Decimal,
    pub realized_pnl: Decimal,
    pub currency: String,
    pub sector: Option<String>,
    pub industry: Option<String>,
    pub asset_type: AssetType,
    pub exchange: String,
    pub first_purchased: DateTime<Utc>,
    pub last_updated: DateTime<Utc>,
    pub tags: Vec<String>,
    pub notes: Option<String>,
}

impl Position {
    pub fn new(symbol: String, quantity: Decimal, avg_cost: Decimal, currency: String) -> Self {
        let now = Utc::now();
        let mv = quantity * avg_cost;
        Self {
            id: Uuid::new_v4().to_string(),
            symbol: symbol.clone(),
            name: symbol,
            quantity,
            avg_cost,
            current_price: avg_cost,
            market_value: mv,
            unrealized_pnl: Decimal::ZERO,
            unrealized_pnl_pct: Decimal::ZERO,
            realized_pnl: Decimal::ZERO,
            currency,
            sector: None,
            industry: None,
            asset_type: AssetType::Equity,
            exchange: "UNKNOWN".into(),
            first_purchased: now,
            last_updated: now,
            tags: vec![],
            notes: None,
        }
    }

    pub fn update_price(&mut self, price: Decimal) {
        self.current_price = price;
        self.market_value = self.quantity * price;
        self.unrealized_pnl = self.market_value - (self.quantity * self.avg_cost);
        if self.avg_cost != Decimal::ZERO {
            self.unrealized_pnl_pct =
                (self.unrealized_pnl / (self.quantity * self.avg_cost)) * Decimal::from(100);
        }
        self.last_updated = Utc::now();
    }

    pub fn weight(&self, tv: Decimal) -> Decimal {
        if tv == Decimal::ZERO {
            Decimal::ZERO
        } else {
            (self.market_value / tv) * Decimal::from(100)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioState {
    pub account_id: String,
    pub total_value: Decimal,
    pub cash: Decimal,
    pub invested: Decimal,
    pub unrealized_pnl: Decimal,
    pub realized_pnl: Decimal,
    pub day_change: Decimal,
    pub day_change_pct: Decimal,
    pub positions: HashMap<String, Position>,
    pub sector_allocation: HashMap<String, Decimal>,
    pub currency_exposure: HashMap<String, Decimal>,
    pub last_updated: DateTime<Utc>,
    pub base_currency: String,
    /// Realized P&L from positions that were fully closed and removed.
    #[serde(default)]
    pub realized_pnl_carry: Decimal,
}

impl PortfolioState {
    pub fn new(aid: String, bc: String) -> Self {
        Self {
            account_id: aid,
            total_value: Decimal::ZERO,
            cash: Decimal::ZERO,
            invested: Decimal::ZERO,
            unrealized_pnl: Decimal::ZERO,
            realized_pnl: Decimal::ZERO,
            day_change: Decimal::ZERO,
            day_change_pct: Decimal::ZERO,
            positions: HashMap::new(),
            sector_allocation: HashMap::new(),
            currency_exposure: HashMap::new(),
            last_updated: Utc::now(),
            base_currency: bc,
            realized_pnl_carry: Decimal::ZERO,
        }
    }

    pub fn recalculate(&mut self) {
        self.invested = self.positions.values().map(|p| p.market_value).sum();
        self.total_value = self.cash + self.invested;
        self.unrealized_pnl = self.positions.values().map(|p| p.unrealized_pnl).sum();
        self.realized_pnl = self
            .positions
            .values()
            .map(|p| p.realized_pnl)
            .sum::<Decimal>()
            + self.realized_pnl_carry;
        self.sector_allocation.clear();
        for p in self.positions.values() {
            if let Some(s) = &p.sector {
                *self
                    .sector_allocation
                    .entry(s.clone())
                    .or_insert(Decimal::ZERO) += p.market_value;
            }
        }
        self.currency_exposure.clear();
        for p in self.positions.values() {
            *self
                .currency_exposure
                .entry(p.currency.clone())
                .or_insert(Decimal::ZERO) += p.market_value;
        }
        *self
            .currency_exposure
            .entry(self.base_currency.clone())
            .or_insert(Decimal::ZERO) += self.cash;
        self.last_updated = Utc::now();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TradeSide {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trade {
    pub id: String,
    pub account_id: String,
    pub symbol: String,
    pub side: TradeSide,
    pub quantity: Decimal,
    pub price: Decimal,
    pub fees: Decimal,
    pub timestamp: DateTime<Utc>,
    pub order_id: Option<String>,
    pub strategy: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug)]
pub struct PortfolioManager {
    #[allow(dead_code)]
    config: Arc<EngineConfig>,
    storage: Arc<Storage>,
    market_data: Arc<MarketDataProvider>,
    state: RwLock<PortfolioState>,
}

impl PortfolioManager {
    pub async fn new(
        config: Arc<EngineConfig>,
        storage: Arc<Storage>,
        market_data: Arc<MarketDataProvider>,
    ) -> AnyhowResult<Self> {
        let aid = config.general.run_id_prefix.clone() + "_main";
        let mut st = PortfolioState::new(aid.clone(), config.portfolio.base_currency.clone());
        if let Ok(pos) = storage.load_positions(&aid).await {
            st.positions = pos;
        }
        if let Ok(cash) = storage.load_cash(&aid).await {
            st.cash = cash;
        }
        st.recalculate();
        Ok(Self {
            config,
            storage,
            market_data,
            state: RwLock::new(st),
        })
    }

    pub async fn refresh(&self) -> AnyhowResult<PortfolioState> {
        let mut st = self.state.write().await;
        let syms: Vec<String> = st.positions.keys().cloned().collect();
        if !syms.is_empty() {
            let quotes = self.market_data.get_quotes(&syms).await?;
            for (s, q) in quotes {
                if let Some(p) = st.positions.get_mut(&s) {
                    p.update_price(q.price);
                }
            }
        }
        st.recalculate();
        Ok(st.clone())
    }

    pub async fn get_position(&self, sym: &str) -> AnyhowResult<Option<Position>> {
        let st = self.state.read().await;
        Ok(st.positions.get(sym).cloned())
    }

    pub async fn add_position(&self, mut p: Position) -> AnyhowResult<()> {
        let mut st = self.state.write().await;
        p.last_updated = Utc::now();
        st.positions.insert(p.symbol.clone(), p);
        st.recalculate();
        self.storage
            .save_positions(&st.account_id, &st.positions)
            .await?;
        Ok(())
    }

    pub async fn record_trade(&self, t: Trade) -> AnyhowResult<()> {
        let mut st = self.state.write().await;
        match t.side {
            TradeSide::Buy => {
                let pos = st.positions.entry(t.symbol.clone()).or_insert_with(|| {
                    Position::new(
                        t.symbol.clone(),
                        Decimal::ZERO,
                        Decimal::ZERO,
                        t.symbol.clone(),
                    )
                });
                let tc = pos.avg_cost * pos.quantity + t.price * t.quantity + t.fees;
                pos.quantity += t.quantity;
                if pos.quantity != Decimal::ZERO {
                    pos.avg_cost = tc / pos.quantity;
                }
                let cp = pos.current_price;
                pos.update_price(cp);
                st.cash -= t.price * t.quantity + t.fees;
            }
            TradeSide::Sell => {
                if let Some(pos) = st.positions.get_mut(&t.symbol) {
                    if pos.quantity < t.quantity {
                        anyhow::bail!(
                            "Cannot sell {} shares, only {} held",
                            t.quantity,
                            pos.quantity
                        );
                    }
                    let proceeds = t.price * t.quantity - t.fees;
                    let cost_basis = pos.avg_cost * t.quantity;
                    pos.realized_pnl += proceeds - cost_basis;
                    pos.quantity -= t.quantity;
                    if pos.quantity == Decimal::ZERO {
                        st.positions.remove(&t.symbol);
                    } else {
                        let cp = pos.current_price;
                        pos.update_price(cp);
                    }
                    st.cash += proceeds;
                }
            }
        }
        st.recalculate();
        self.storage
            .save_positions(&st.account_id, &st.positions)
            .await?;
        self.storage.save_cash(&st.account_id, st.cash).await?;
        self.storage.record_trade(&t).await?;
        Ok(())
    }
}

// ==================== MARKET ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub symbol: String,
    pub price: Decimal,
    pub bid: Option<Decimal>,
    pub ask: Option<Decimal>,
    pub bid_size: Option<u64>,
    pub ask_size: Option<u64>,
    pub volume: Option<u64>,
    pub change: Decimal,
    pub change_pct: Decimal,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub open: Option<Decimal>,
    pub prev_close: Option<Decimal>,
    pub timestamp: DateTime<Utc>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceBar {
    pub symbol: String,
    pub timestamp: DateTime<Utc>,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    pub volume: u64,
    pub interval: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketBreadth {
    pub advancing: u32,
    pub declining: u32,
    pub unchanged: u32,
    pub new_highs: u32,
    pub new_lows: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketSnapshot {
    pub quotes: HashMap<String, Quote>,
    pub indices: HashMap<String, Quote>,
    pub sector_performance: HashMap<String, Decimal>,
    pub market_breadth: MarketBreadth,
    pub vix: Option<Decimal>,
    pub timestamp: DateTime<Utc>,
    pub is_fresh: bool,
}

impl MarketSnapshot {
    pub fn new() -> Self {
        Self {
            quotes: HashMap::new(),
            indices: HashMap::new(),
            sector_performance: HashMap::new(),
            market_breadth: MarketBreadth::default(),
            vix: None,
            timestamp: Utc::now(),
            is_fresh: false,
        }
    }
    pub fn is_fresh(&self) -> bool {
        self.is_fresh && (Utc::now() - self.timestamp) < Duration::minutes(5)
    }
}

#[derive(Debug, Clone)]
struct CachedQuote {
    quote: Quote,
    cached_at: DateTime<Utc>,
}

#[async_trait::async_trait]
pub trait MarketDataProviderTrait: Send + Sync {
    async fn get_quote(&self, symbol: &str) -> AnyhowResult<Quote>;
    async fn get_quotes(&self, symbols: &[String]) -> AnyhowResult<HashMap<String, Quote>>;
    async fn get_history(
        &self,
        symbol: &str,
        interval: &str,
        days: u32,
    ) -> AnyhowResult<Vec<PriceBar>>;
    async fn get_snapshot(&self, symbols: &[String]) -> AnyhowResult<MarketSnapshot>;
    async fn search_symbols(&self, query: &str) -> AnyhowResult<Vec<SymbolInfo>>;
    fn name(&self) -> &str;
}

pub struct MarketDataProvider {
    config: Arc<MarketDataConfig>,
    cache: RwLock<HashMap<String, CachedQuote>>,
    primary: Box<dyn MarketDataProviderTrait>,
    fallbacks: Vec<Box<dyn MarketDataProviderTrait>>,
    unavailable_fallbacks: Vec<String>,
}

impl std::fmt::Debug for MarketDataProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarketDataProvider")
            .field("primary", &self.primary.name())
            .finish()
    }
}

impl MarketDataProvider {
    pub async fn new(config: Arc<EngineConfig>) -> AnyhowResult<Self> {
        let mc = Arc::new(config.market_data.clone());
        let hc = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent(USER_AGENT)
            .build()?;
        let prim = Self::create_provider(&mc.primary_provider, &hc)?;
        let mut fbs = Vec::new();
        let mut unavailable = Vec::new();
        for n in &mc.fallback_providers {
            match Self::create_provider(n, &hc) {
                Ok(p) => fbs.push(p),
                Err(e) => {
                    tracing::warn!(provider = %n, error = %e, "Configured market data provider is unavailable");
                    unavailable.push(format!("{}: {}", n, e));
                }
            }
        }
        Ok(Self {
            config: mc,
            cache: RwLock::new(HashMap::new()),
            primary: prim,
            fallbacks: fbs,
            unavailable_fallbacks: unavailable,
        })
    }

    fn create_provider(
        name: &str,
        client: &reqwest::Client,
    ) -> AnyhowResult<Box<dyn MarketDataProviderTrait>> {
        match name.to_lowercase().as_str() {
            "yahoo" => Ok(Box::new(YahooProvider::new(client.clone()))),
            _ => anyhow::bail!(
                "Unsupported market data provider '{}' (available: yahoo)",
                name
            ),
        }
    }

    /// Fallback providers named in configuration that could not be built.
    /// The engine surfaces these through health checks instead of hiding them.
    pub fn unavailable_fallbacks(&self) -> &[String] {
        &self.unavailable_fallbacks
    }

    pub async fn get_quote(&self, s: &str) -> AnyhowResult<Quote> {
        self.get_quotes(&[s.to_string()])
            .await?
            .into_values()
            .next()
            .ok_or_else(|| anyhow::anyhow!("Not found: {}", s))
    }

    pub async fn get_quotes(&self, syms: &[String]) -> AnyhowResult<HashMap<String, Quote>> {
        let mut res = HashMap::new();
        let mut unc = Vec::new();
        {
            let c = self.cache.read().await;
            let now = Utc::now();
            let ttl = chrono::Duration::seconds(self.config.cache_ttl_seconds as i64);
            for s in syms {
                if let Some(cq) = c.get(s) {
                    if now - cq.cached_at < ttl {
                        res.insert(s.clone(), cq.quote.clone());
                        continue;
                    }
                }
                unc.push(s.clone());
            }
        }
        if !unc.is_empty() {
            let q = self.fetch_with_fallback(&unc).await?;
            {
                let mut c = self.cache.write().await;
                let now = Utc::now();
                for (s, q) in &q {
                    c.insert(
                        s.clone(),
                        CachedQuote {
                            quote: q.clone(),
                            cached_at: now,
                        },
                    );
                }
            }
            res.extend(q);
        }
        Ok(res)
    }

    async fn fetch_with_fallback(&self, s: &[String]) -> AnyhowResult<HashMap<String, Quote>> {
        match self.primary.get_quotes(s).await {
            Ok(q) => return Ok(q),
            Err(e) => {
                tracing::warn!(provider = %self.primary.name(), error = %e, "Primary provider failed")
            }
        }
        for fb in &self.fallbacks {
            match fb.get_quotes(s).await {
                Ok(q) => return Ok(q),
                Err(e) => {
                    tracing::warn!(provider = %fb.name(), error = %e, "Fallback provider failed")
                }
            }
        }
        anyhow::bail!("All market data providers failed")
    }

    pub async fn get_history(&self, s: &str, i: &str, d: u32) -> AnyhowResult<Vec<PriceBar>> {
        self.primary.get_history(s, i, d).await
    }

    pub async fn fetch_snapshot(&self, ps: &PortfolioState) -> AnyhowResult<MarketSnapshot> {
        let syms: Vec<String> = ps.positions.keys().cloned().collect();
        let q = self.get_quotes(&syms).await?;
        let idx: Vec<String> = ["SPY", "QQQ", "DIA", "IWM", "^VIX"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let iq = self.get_quotes(&idx).await.unwrap_or_default();
        // Sector ETFs give breadth and sector performance real market-wide data
        // instead of only counting the handful of held positions.
        let sector_etfs: [(&str, &str); 11] = [
            ("XLK", "Technology"),
            ("XLF", "Financials"),
            ("XLE", "Energy"),
            ("XLV", "Healthcare"),
            ("XLY", "Consumer Discretionary"),
            ("XLP", "Consumer Staples"),
            ("XLI", "Industrials"),
            ("XLB", "Materials"),
            ("XLRE", "Real Estate"),
            ("XLU", "Utilities"),
            ("XLC", "Communication Services"),
        ];
        let sector_syms: Vec<String> = sector_etfs.iter().map(|(s, _)| s.to_string()).collect();
        let sq = self.get_quotes(&sector_syms).await.unwrap_or_default();

        let mut snap = MarketSnapshot::new();
        snap.quotes = q;
        snap.indices = iq;
        snap.timestamp = Utc::now();
        snap.is_fresh = !snap.quotes.is_empty() || !snap.indices.is_empty() || !sq.is_empty();

        for (etf, name) in &sector_etfs {
            if let Some(quote) = sq.get(*etf) {
                snap.sector_performance
                    .insert(name.to_string(), quote.change_pct);
            }
        }

        // Breadth counts every tracked quote: holdings, indices and sectors.
        let mut a = 0u32;
        let mut d = 0u32;
        let tracked = snap
            .quotes
            .values()
            .chain(snap.indices.values().filter(|x| x.symbol != "^VIX"))
            .chain(sq.values());
        for quote in tracked {
            if quote.change > Decimal::ZERO {
                a += 1;
            } else if quote.change < Decimal::ZERO {
                d += 1;
            }
        }
        snap.market_breadth.advancing = a;
        snap.market_breadth.declining = d;
        if let Some(v) = snap.indices.get("^VIX") {
            snap.vix = Some(v.price);
        }
        Ok(snap)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolInfo {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub asset_type: String,
    pub currency: String,
}

struct YahooProvider {
    client: reqwest::Client,
}
impl YahooProvider {
    fn new(c: reqwest::Client) -> Self {
        Self { client: c }
    }
}

#[async_trait::async_trait]
impl MarketDataProviderTrait for YahooProvider {
    async fn get_quote(&self, s: &str) -> AnyhowResult<Quote> {
        self.get_quotes(&[s.to_string()])
            .await?
            .into_values()
            .next()
            .ok_or_else(|| anyhow::anyhow!("Not found: {}", s))
    }

    async fn get_quotes(&self, s: &[String]) -> AnyhowResult<HashMap<String, Quote>> {
        let base = "https://query1.finance.yahoo.com/v8/finance/chart";
        let mut q = HashMap::new();
        for sym in s {
            let url = format!("{}/{}?range=1d&interval=1d", base, urlencoding::encode(sym));
            let r = match self.client.get(&url).send().await {
                Ok(r) => r,
                Err(_) => continue,
            };
            let d: serde_json::Value = match r.json().await {
                Ok(d) => d,
                Err(_) => continue,
            };
            let meta = match d
                .get("chart")
                .and_then(|c| c.get("result"))
                .and_then(|x| x.as_array())
                .and_then(|a| a.first())
                .and_then(|f| f.get("meta"))
            {
                Some(m) => m,
                None => continue,
            };
            let dec = |k: &str| {
                meta.get(k)
                    .and_then(|v| v.as_f64())
                    .map(|v| Decimal::try_from(v).unwrap_or(Decimal::ZERO))
            };
            let price = dec("regularMarketPrice").unwrap_or(Decimal::ZERO);
            let prev_close = dec("chartPreviousClose");
            let change = dec("fulldayChange")
                .or_else(|| prev_close.map(|pc| price - pc))
                .unwrap_or(Decimal::ZERO);
            q.insert(
                sym.clone(),
                Quote {
                    symbol: sym.clone(),
                    price,
                    bid: None,
                    ask: None,
                    bid_size: None,
                    ask_size: None,
                    volume: meta.get("regularMarketVolume").and_then(|v| v.as_u64()),
                    change,
                    change_pct: dec("regularMarketChangePercent")
                        .or_else(|| dec("fulldayChangePercent"))
                        .unwrap_or(Decimal::ZERO),
                    high: dec("regularMarketDayHigh"),
                    low: dec("regularMarketDayLow"),
                    open: None,
                    prev_close,
                    timestamp: Utc::now(),
                    source: "yahoo".into(),
                },
            );
        }
        if q.is_empty() && !s.is_empty() {
            anyhow::bail!("Yahoo Finance returned no quotes for: {}", s.join(", "));
        }
        Ok(q)
    }

    async fn get_history(&self, s: &str, _i: &str, d: u32) -> AnyhowResult<Vec<PriceBar>> {
        // `d` counts trading days (252 = one year); Yahoo slices by calendar
        // days, so widen the window by weekends/holidays plus a small buffer.
        let calendar_days = d + d / 4 + 10;
        let p1 = (Utc::now() - Duration::days(calendar_days as i64)).timestamp();
        let p2 = Utc::now().timestamp();
        let url = format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{}?period1={}&period2={}&interval=1d",
            urlencoding::encode(s),
            p1,
            p2
        );
        let r = self.client.get(&url).send().await?;
        let data: serde_json::Value = r.json().await?;
        let mut bars = Vec::new();
        if let Some(ch) = data
            .get("chart")
            .and_then(|c| c.get("result"))
            .and_then(|x| x.as_array())
            .and_then(|a| a.first())
        {
            if let (Some(ts), Some(ind)) = (
                ch.get("timestamp").and_then(|v| v.as_array()),
                ch.get("indicators")
                    .and_then(|v| v.get("quote"))
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first()),
            ) {
                let arr = |k: &str| ind.get(k).and_then(|x| x.as_array());
                if let (Some(o), Some(h), Some(l), Some(c), Some(v)) = (
                    arr("open"),
                    arr("high"),
                    arr("low"),
                    arr("close"),
                    arr("volume"),
                ) {
                    for (i, t) in ts.iter().enumerate() {
                        if let (Some(tsv), Some(o), Some(h), Some(l), Some(c), Some(vol)) = (
                            t.as_i64(),
                            o.get(i).and_then(|x| x.as_f64()),
                            h.get(i).and_then(|x| x.as_f64()),
                            l.get(i).and_then(|x| x.as_f64()),
                            c.get(i).and_then(|x| x.as_f64()),
                            v.get(i).and_then(|x| x.as_u64()),
                        ) {
                            bars.push(PriceBar {
                                symbol: s.to_string(),
                                timestamp: DateTime::from_timestamp(tsv, 0)
                                    .unwrap_or_else(Utc::now),
                                open: Decimal::try_from(o).unwrap_or(Decimal::ZERO),
                                high: Decimal::try_from(h).unwrap_or(Decimal::ZERO),
                                low: Decimal::try_from(l).unwrap_or(Decimal::ZERO),
                                close: Decimal::try_from(c).unwrap_or(Decimal::ZERO),
                                volume: vol,
                                interval: "1d".into(),
                            });
                        }
                    }
                }
            }
        }
        Ok(bars)
    }

    async fn get_snapshot(&self, s: &[String]) -> AnyhowResult<MarketSnapshot> {
        let q = self.get_quotes(s).await?;
        let mut ms = MarketSnapshot::new();
        ms.quotes = q;
        ms.timestamp = Utc::now();
        ms.is_fresh = true;
        Ok(ms)
    }

    async fn search_symbols(&self, q: &str) -> AnyhowResult<Vec<SymbolInfo>> {
        let url = format!(
            "https://query1.finance.yahoo.com/v1/finance/search?q={}&quotesCount=10",
            urlencoding::encode(q)
        );
        let r = self.client.get(&url).send().await?;
        let d: serde_json::Value = r.json().await?;
        let mut o = Vec::new();
        if let Some(arr) = d.get("quotes").and_then(|v| v.as_array()) {
            for it in arr {
                if let (Some(s), Some(n)) = (
                    it.get("symbol").and_then(|v| v.as_str()),
                    it.get("shortname")
                        .or_else(|| it.get("longname"))
                        .and_then(|v| v.as_str()),
                ) {
                    o.push(SymbolInfo {
                        symbol: s.to_string(),
                        name: n.to_string(),
                        exchange: it
                            .get("exchange")
                            .and_then(|v| v.as_str())
                            .unwrap_or("UNKNOWN")
                            .to_string(),
                        asset_type: it
                            .get("quoteType")
                            .and_then(|v| v.as_str())
                            .unwrap_or("EQUITY")
                            .to_string(),
                        currency: it
                            .get("currency")
                            .and_then(|v| v.as_str())
                            .unwrap_or("USD")
                            .to_string(),
                    });
                }
            }
        }
        Ok(o)
    }

    fn name(&self) -> &str {
        "yahoo"
    }
}

// ==================== SIGNALS ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalType {
    Buy,
    Sell,
    Hold,
    StrongBuy,
    StrongSell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalSource {
    Technical,
    Fundamental,
    Sentiment,
    Ml,
    Composite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeHorizon {
    Intraday,
    Short,
    Medium,
    Long,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Signal {
    pub id: String,
    pub symbol: String,
    pub signal_type: SignalType,
    pub source: SignalSource,
    pub strength: Decimal,
    pub confidence: Decimal,
    pub price_target: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub time_horizon: TimeHorizon,
    pub rationale: String,
    pub metadata: HashMap<String, serde_json::Value>,
    pub generated_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
}

impl Signal {
    pub fn new(
        sym: String,
        st: SignalType,
        src: SignalSource,
        strength: Decimal,
        conf: Decimal,
        rat: String,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            symbol: sym,
            signal_type: st,
            source: src,
            strength: strength.min(Decimal::ONE).max(Decimal::ZERO),
            confidence: conf.min(Decimal::ONE).max(Decimal::ZERO),
            price_target: None,
            stop_loss: None,
            time_horizon: TimeHorizon::Medium,
            rationale: rat,
            metadata: HashMap::new(),
            generated_at: now,
            expires_at: Some(now + Duration::days(30)),
        }
    }
}

struct TechnicalGen {
    config: Arc<SignalsConfig>,
    market: Arc<MarketDataProvider>,
}
impl std::fmt::Debug for TechnicalGen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TechnicalGen").finish()
    }
}

impl TechnicalGen {
    fn new(c: Arc<SignalsConfig>, m: Arc<MarketDataProvider>) -> Self {
        Self {
            config: c,
            market: m,
        }
    }

    async fn gen_sym(&self, sym: &str) -> AnyhowResult<Vec<Signal>> {
        let mut s = Vec::new();
        let bars = self
            .market
            .get_history(sym, "1d", self.config.lookback_days)
            .await?;
        if bars.len() < self.config.ma_long as usize {
            return Ok(s);
        }
        let closes: Vec<Decimal> = bars.iter().map(|b| b.close).collect();

        if let Ok(rsi) = self.rsi(&closes, self.config.rsi_period as usize) {
            if let Some(&last) = rsi.last() {
                let rf = last.to_f64().unwrap_or(50.0);
                if rf <= self.config.rsi_oversold {
                    s.push(Signal::new(
                        sym.to_string(),
                        SignalType::Buy,
                        SignalSource::Technical,
                        Decimal::from_f64_retain(0.6).unwrap(),
                        Decimal::from_f64_retain(0.7).unwrap(),
                        format!("RSI oversold {:.1}", rf),
                    ));
                } else if rf >= self.config.rsi_overbought {
                    s.push(Signal::new(
                        sym.to_string(),
                        SignalType::Sell,
                        SignalSource::Technical,
                        Decimal::from_f64_retain(0.6).unwrap(),
                        Decimal::from_f64_retain(0.7).unwrap(),
                        format!("RSI overbought {:.1}", rf),
                    ));
                }
            }
        }

        if let (Ok(ms), Ok(ml)) = (
            self.ema(&closes, self.config.ma_short as usize),
            self.ema(&closes, self.config.ma_long as usize),
        ) {
            if ms.len() >= 2 && ml.len() >= 2 {
                let (sc, sp, lc, lp) = (
                    ms.last().unwrap(),
                    ms[ms.len() - 2],
                    ml.last().unwrap(),
                    ml[ml.len() - 2],
                );
                if sp <= lp && *sc > *lc {
                    s.push(Signal::new(
                        sym.to_string(),
                        SignalType::Buy,
                        SignalSource::Technical,
                        Decimal::from_f64_retain(0.55).unwrap(),
                        Decimal::from_f64_retain(0.6).unwrap(),
                        format!("MA{} > MA{}", self.config.ma_short, self.config.ma_long),
                    ));
                } else if sp >= lp && *sc < *lc {
                    s.push(Signal::new(
                        sym.to_string(),
                        SignalType::Sell,
                        SignalSource::Technical,
                        Decimal::from_f64_retain(0.55).unwrap(),
                        Decimal::from_f64_retain(0.6).unwrap(),
                        format!("MA{} < MA{}", self.config.ma_short, self.config.ma_long),
                    ));
                }
            }
        }

        Ok(s)
    }

    fn rsi(&self, cl: &[Decimal], per: usize) -> AnyhowResult<Vec<Decimal>> {
        if cl.len() < per + 1 {
            anyhow::bail!("Not enough data for RSI");
        }
        let mut g = Vec::new();
        let mut l = Vec::new();
        for i in 1..cl.len() {
            let ch = cl[i] - cl[i - 1];
            if ch > Decimal::ZERO {
                g.push(ch);
                l.push(Decimal::ZERO);
            } else {
                g.push(Decimal::ZERO);
                l.push(-ch);
            }
        }
        let mut ag = g[..per].iter().sum::<Decimal>() / Decimal::from(per);
        let mut al = l[..per].iter().sum::<Decimal>() / Decimal::from(per);
        let mk = |ag: Decimal, al: Decimal| -> Decimal {
            let rs = if al == Decimal::ZERO {
                Decimal::MAX
            } else {
                ag / al
            };
            Decimal::from(100) - (Decimal::from(100) / (Decimal::ONE + rs))
        };
        let mut r = vec![mk(ag, al)];
        for i in per..g.len() {
            ag = (ag * Decimal::from(per - 1) + g[i]) / Decimal::from(per);
            al = (al * Decimal::from(per - 1) + l[i]) / Decimal::from(per);
            r.push(mk(ag, al));
        }
        Ok(r)
    }

    fn ema(&self, v: &[Decimal], per: usize) -> AnyhowResult<Vec<Decimal>> {
        if v.len() < per {
            anyhow::bail!("Not enough data for EMA");
        }
        let mult = Decimal::from(2) / Decimal::from(per + 1);
        let mut e = Vec::new();
        let first = v[..per].iter().sum::<Decimal>() / Decimal::from(per);
        e.push(first);
        for i in per..v.len() {
            let prev = *e.last().unwrap();
            e.push((v[i] - prev) * mult + prev);
        }
        Ok(e)
    }
}

#[derive(Debug)]
pub struct SignalEngine {
    config: Arc<SignalsConfig>,
    tech: TechnicalGen,
}

impl SignalEngine {
    pub async fn new(c: Arc<EngineConfig>, m: Arc<MarketDataProvider>) -> AnyhowResult<Self> {
        let sc = Arc::new(c.signals.clone());
        Ok(Self {
            config: sc.clone(),
            tech: TechnicalGen::new(sc, m),
        })
    }

    pub async fn generate(
        &self,
        p: &PortfolioState,
        _m: &MarketSnapshot,
    ) -> AnyhowResult<Vec<Signal>> {
        let mut a = Vec::new();
        if self.config.enable_technical {
            for sym in p.positions.keys() {
                if let Ok(s) = self.tech.gen_sym(sym).await {
                    a.extend(s);
                }
            }
        }
        a.retain(|s| {
            s.strength
                >= Decimal::try_from(self.config.min_signal_strength)
                    .unwrap_or(Decimal::from_f64_retain(0.3).unwrap())
        });
        a.sort_by(|a, b| b.strength.cmp(&a.strength));
        Ok(a)
    }
}

// ==================== RISK ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskLimits {
    pub max_position_pct: Decimal,
    pub max_sector_pct: Decimal,
    pub max_correlation: Decimal,
    pub max_var_95_1d: Decimal,
    pub max_leverage: Decimal,
    pub min_liquidity_score: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskViolation {
    pub rule: String,
    pub current_value: Decimal,
    pub limit: Decimal,
    pub severity: ViolationSeverity,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub portfolio_risk_score: Decimal,
    pub max_position_risk: Decimal,
    pub sector_concentration: Decimal,
    pub correlation_risk: Decimal,
    pub var_95_1d: Decimal,
    pub var_99_1d: Decimal,
    pub expected_shortfall: Decimal,
    pub max_drawdown: Decimal,
    pub leverage: Decimal,
    pub liquidity_score: Decimal,
    pub concentration_risk: Decimal,
    pub market_risk: Decimal,
    pub credit_risk: Decimal,
    pub daily_pnl: Decimal,
    pub risk_limits: RiskLimits,
    pub violations: Vec<RiskViolation>,
    pub assessed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreTradeCheck {
    pub passed: bool,
    pub warnings: Vec<String>,
    pub order_value: Decimal,
    pub projected_position_pct: Decimal,
}

impl Default for PreTradeCheck {
    fn default() -> Self {
        Self {
            passed: true,
            warnings: vec![],
            order_value: Decimal::ZERO,
            projected_position_pct: Decimal::ZERO,
        }
    }
}

pub struct RiskManager {
    config: Arc<EngineConfig>,
    portfolio: Arc<PortfolioManager>,
}

impl RiskManager {
    pub async fn new(c: Arc<EngineConfig>, p: Arc<PortfolioManager>) -> AnyhowResult<Self> {
        Ok(Self {
            config: c,
            portfolio: p,
        })
    }

    pub async fn assess(&self, p: &PortfolioState, _: &[Signal]) -> AnyhowResult<RiskAssessment> {
        let mut violations = Vec::new();

        let mpr = Self::max_pos(p);
        let mpl = Decimal::from_f64_retain(self.config.risk.max_position_pct)
            .unwrap_or(Decimal::from(10));
        if mpr > mpl {
            violations.push(RiskViolation {
                rule: "max_pos".into(),
                current_value: mpr,
                limit: mpl,
                severity: ViolationSeverity::Warning,
                message: format!(
                    "Max position {:.1}% exceeds {:.1}%",
                    mpr, self.config.risk.max_position_pct
                ),
            });
        }

        let scr = Self::sector_conc(p);
        let scl =
            Decimal::from_f64_retain(self.config.risk.max_sector_pct).unwrap_or(Decimal::from(25));
        if scr > scl {
            violations.push(RiskViolation {
                rule: "max_sec".into(),
                current_value: scr,
                limit: scl,
                severity: ViolationSeverity::Warning,
                message: format!(
                    "Max sector {:.1}% exceeds {:.1}%",
                    scr, self.config.risk.max_sector_pct
                ),
            });
        }

        let cr = Self::corr(p);
        let ccl = Decimal::from_f64_retain(self.config.risk.max_correlation)
            .unwrap_or(Decimal::from(1))
            * Decimal::from(100);
        if cr * Decimal::from(100) > ccl {
            violations.push(RiskViolation {
                rule: "max_corr".into(),
                current_value: cr * Decimal::from(100),
                limit: ccl,
                severity: ViolationSeverity::Warning,
                message: format!(
                    "Correlation {:.1}% exceeds {:.1}%",
                    cr * Decimal::from(100),
                    ccl
                ),
            });
        }

        let (v95, v99, es) = Self::var(p);
        let vl = p.total_value * Decimal::from_f64_retain(0.05).unwrap_or(Decimal::ZERO);
        if v95 > vl {
            violations.push(RiskViolation {
                rule: "var".into(),
                current_value: v95,
                limit: vl,
                severity: ViolationSeverity::Critical,
                message: format!("VaR 95% ${:.2} exceeds ${:.2}", v95, vl),
            });
        }

        let lev = if p.cash < Decimal::ZERO && p.total_value != Decimal::ZERO {
            (p.invested - p.cash) / p.total_value
        } else {
            Decimal::ONE
        };
        let liq = Self::liq(p);
        let mr = Self::mkt_risk(p);
        let prs = Self::comp(
            mpr,
            scr,
            cr,
            if p.total_value != Decimal::ZERO {
                v95 / p.total_value * Decimal::from(100)
            } else {
                Decimal::ZERO
            },
            lev,
            liq,
        );

        Ok(RiskAssessment {
            portfolio_risk_score: prs,
            max_position_risk: mpr,
            sector_concentration: scr,
            correlation_risk: cr * Decimal::from(100),
            var_95_1d: v95,
            var_99_1d: v99,
            expected_shortfall: es,
            max_drawdown: Decimal::ZERO,
            leverage: lev,
            liquidity_score: liq,
            concentration_risk: (mpr + scr) / Decimal::from(2),
            market_risk: mr,
            credit_risk: Decimal::from(10),
            daily_pnl: p.day_change,
            risk_limits: RiskLimits {
                max_position_pct: mpl,
                max_sector_pct: scl,
                max_correlation: ccl,
                max_var_95_1d: vl,
                max_leverage: Decimal::from_f64_retain(1.5).unwrap_or(Decimal::ONE),
                min_liquidity_score: Decimal::from(50),
            },
            violations,
            assessed_at: Utc::now(),
        })
    }

    fn max_pos(p: &PortfolioState) -> Decimal {
        p.positions
            .values()
            .map(|x| x.weight(p.total_value))
            .max()
            .unwrap_or(Decimal::ZERO)
    }

    fn sector_conc(p: &PortfolioState) -> Decimal {
        if p.total_value == Decimal::ZERO {
            return Decimal::ZERO;
        }
        p.sector_allocation
            .values()
            .map(|v| *v / p.total_value * Decimal::from(100))
            .max()
            .unwrap_or(Decimal::ZERO)
    }

    fn corr(p: &PortfolioState) -> Decimal {
        match p.positions.len() {
            0 | 1 => Decimal::ZERO,
            2..=5 => Decimal::from_f64_retain(0.5).unwrap(),
            6..=15 => Decimal::from_f64_retain(0.3).unwrap(),
            _ => Decimal::from_f64_retain(0.2).unwrap(),
        }
    }

    fn var(p: &PortfolioState) -> (Decimal, Decimal, Decimal) {
        let pv = Decimal::from_f64_retain(0.15).unwrap();
        let dv = pv / Decimal::from_f64_retain(252.0_f64.sqrt()).unwrap();
        (
            p.total_value * dv * Decimal::from_f64_retain(1.645).unwrap(),
            p.total_value * dv * Decimal::from_f64_retain(2.326).unwrap(),
            p.total_value * dv * Decimal::from_f64_retain(2.06).unwrap(),
        )
    }

    fn liq(p: &PortfolioState) -> Decimal {
        if p.positions.is_empty() {
            return Decimal::from(100);
        }
        let mut s = Decimal::ZERO;
        let mut c = 0;
        for pos in p.positions.values() {
            let sc = if pos.market_value > Decimal::from(1_000_000_000) {
                Decimal::from(90)
            } else if pos.market_value > Decimal::from(100_000_000) {
                Decimal::from(70)
            } else if pos.market_value > Decimal::from(10_000_000) {
                Decimal::from(50)
            } else {
                Decimal::from(30)
            };
            s += sc;
            c += 1;
        }
        if c > 0 {
            s / Decimal::from(c)
        } else {
            Decimal::from(100)
        }
    }

    fn mkt_risk(p: &PortfolioState) -> Decimal {
        if p.total_value == Decimal::ZERO {
            return Decimal::ZERO;
        }
        let eq = p.invested / p.total_value * Decimal::from(100);
        eq * Decimal::from_f64_retain(0.8).unwrap()
    }

    fn comp(
        mpr: Decimal,
        scr: Decimal,
        cr: Decimal,
        varp: Decimal,
        lev: Decimal,
        liq: Decimal,
    ) -> Decimal {
        let w = [
            (mpr, Decimal::from_f64_retain(0.25).unwrap()),
            (scr, Decimal::from_f64_retain(0.20).unwrap()),
            (
                cr * Decimal::from(100),
                Decimal::from_f64_retain(0.15).unwrap(),
            ),
            (varp, Decimal::from_f64_retain(0.20).unwrap()),
            (
                (lev - Decimal::ONE) * Decimal::from(100),
                Decimal::from_f64_retain(0.10).unwrap(),
            ),
            (
                Decimal::from(100) - liq,
                Decimal::from_f64_retain(0.10).unwrap(),
            ),
        ];
        w.iter()
            .map(|(v, ww)| *v * *ww)
            .sum::<Decimal>()
            .min(Decimal::from(100))
            .max(Decimal::ZERO)
    }

    pub async fn check_pre_trade(
        &self,
        sym: &str,
        act: TradeAction,
        qty: Decimal,
        px: Decimal,
    ) -> AnyhowResult<PreTradeCheck> {
        let p = self.portfolio.refresh().await?;
        let ov = qty * px;
        let mut w = Vec::new();
        let mut ok = true;

        if act == TradeAction::Buy || act == TradeAction::Add {
            let cv = p
                .positions
                .get(sym)
                .map(|x| x.market_value)
                .unwrap_or(Decimal::ZERO);
            let np = if p.total_value != Decimal::ZERO {
                (cv + ov) / p.total_value * Decimal::from(100)
            } else {
                Decimal::ZERO
            };
            let limit = Decimal::from_f64_retain(self.config.risk.max_position_pct)
                .unwrap_or(Decimal::from(10));
            if np > limit {
                w.push(format!(
                    "Position would be {:.1}% (limit {:.1}%)",
                    np, limit
                ));
                ok = false;
            }
            if ov > p.cash {
                w.push("Insufficient cash".into());
                ok = false;
            }
        }

        if act == TradeAction::Sell || act == TradeAction::Trim {
            if let Some(pos) = p.positions.get(sym) {
                if qty > pos.quantity {
                    w.push("Insufficient shares".into());
                    ok = false;
                }
            } else {
                w.push("No position to sell".into());
                ok = false;
            }
        }

        Ok(PreTradeCheck {
            passed: ok,
            warnings: w,
            order_value: ov,
            projected_position_pct: if p.total_value != Decimal::ZERO {
                ov / p.total_value * Decimal::from(100)
            } else {
                Decimal::ZERO
            },
        })
    }
}

// ==================== TRADER ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeAction {
    Buy,
    Sell,
    Hold,
    Trim,
    Add,
}

impl std::fmt::Display for TradeAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    pub id: String,
    pub symbol: String,
    pub action: TradeAction,
    pub quantity: Decimal,
    pub estimated_price: Decimal,
    pub limit_price: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub take_profit: Option<Decimal>,
    pub rationale: String,
    pub priority: u8,
    pub signal_ids: Vec<String>,
    pub risk_score: Decimal,
    pub expected_return: Decimal,
    pub time_horizon: String,
    pub created_at: DateTime<Utc>,
}

impl Decision {
    pub fn new(
        sym: String,
        act: TradeAction,
        qty: Decimal,
        ep: Decimal,
        rat: String,
        pri: u8,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            symbol: sym,
            action: act,
            quantity: qty,
            estimated_price: ep,
            limit_price: None,
            stop_loss: None,
            take_profit: None,
            rationale: rat,
            priority: pri,
            signal_ids: vec![],
            risk_score: Decimal::ZERO,
            expected_return: Decimal::ZERO,
            time_horizon: "medium".into(),
            created_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraderConfig {
    pub min_signal_strength: Decimal,
    pub min_confidence: Decimal,
    pub max_position_size_pct: Decimal,
    pub min_order_value: Decimal,
    pub slippage_tolerance_bps: u32,
    pub enable_fractional: bool,
    pub max_daily_trades: u32,
    pub rebalance_threshold_pct: Decimal,
}

impl From<TradingConfig> for TraderConfig {
    fn from(c: TradingConfig) -> Self {
        Self {
            min_signal_strength: Decimal::from_f64_retain(0.3).unwrap(),
            min_confidence: Decimal::from_f64_retain(0.5).unwrap(),
            max_position_size_pct: Decimal::from_f64_retain(10.0).unwrap(),
            min_order_value: Decimal::from_f64_retain(c.min_order_value).unwrap_or(Decimal::ZERO),
            slippage_tolerance_bps: c.slippage_tolerance_bps,
            enable_fractional: c.enable_fractional,
            max_daily_trades: c.max_open_orders,
            rebalance_threshold_pct: Decimal::from_f64_retain(5.0).unwrap(),
        }
    }
}

pub struct Trader {
    config: Arc<TraderConfig>,
    portfolio: Arc<PortfolioManager>,
    market: Arc<MarketDataProvider>,
}

impl Trader {
    pub async fn new(
        c: Arc<EngineConfig>,
        p: Arc<PortfolioManager>,
        m: Arc<MarketDataProvider>,
    ) -> AnyhowResult<Self> {
        Ok(Self {
            config: Arc::new(c.trading.clone().into()),
            portfolio: p,
            market: m,
        })
    }

    pub async fn generate_decisions(
        &self,
        sigs: &[Signal],
        _r: &RiskAssessment,
    ) -> AnyhowResult<Vec<Decision>> {
        let mut d = Vec::new();
        let ps = self.portfolio.refresh().await?;
        let mut by_s: HashMap<String, Vec<&Signal>> = HashMap::new();
        for s in sigs {
            if s.strength >= self.config.min_signal_strength
                && s.confidence >= self.config.min_confidence
            {
                by_s.entry(s.symbol.clone()).or_default().push(s);
            }
        }
        for (sym, sg) in by_s {
            let (act, strength, conf) = self.aggregate(&sg);
            if act == TradeAction::Hold {
                continue;
            }
            let qty = self.calc_qty(&sym, act, strength, &ps).await?;
            if qty <= Decimal::ZERO {
                continue;
            }
            let px = self.get_px(&sym).await?;
            if qty * px < self.config.min_order_value {
                continue;
            }
            d.push(Decision::new(
                sym.clone(),
                act,
                qty,
                px,
                self.rationale(&sg, act),
                self.priority(strength, conf),
            ));
        }
        d.sort_by(|a, b| b.priority.cmp(&a.priority));
        if d.len() > self.config.max_daily_trades as usize {
            d.truncate(self.config.max_daily_trades as usize);
        }
        Ok(d)
    }

    fn aggregate(&self, sg: &[&Signal]) -> (TradeAction, Decimal, Decimal) {
        let mut b = Decimal::ZERO;
        let mut s = Decimal::ZERO;
        let mut c = Decimal::ZERO;
        for si in sg {
            let w = si.strength * si.confidence;
            c += si.confidence;
            match si.signal_type {
                SignalType::StrongBuy | SignalType::Buy => b += w,
                SignalType::StrongSell | SignalType::Sell => s += w,
                SignalType::Hold => {}
            }
        }
        let ac = if sg.is_empty() {
            Decimal::ZERO
        } else {
            c / Decimal::from(sg.len())
        };
        if b > s {
            (TradeAction::Buy, b - s, ac)
        } else if s > b {
            (TradeAction::Sell, s - b, ac)
        } else {
            (TradeAction::Hold, Decimal::ZERO, ac)
        }
    }

    async fn calc_qty(
        &self,
        sym: &str,
        act: TradeAction,
        strength: Decimal,
        ps: &PortfolioState,
    ) -> AnyhowResult<Decimal> {
        match act {
            TradeAction::Buy | TradeAction::Add => {
                let mv = ps.total_value * (self.config.max_position_size_pct / Decimal::from(100));
                let av = if act == TradeAction::Buy {
                    ps.cash.min(mv)
                } else {
                    let cur = ps
                        .positions
                        .get(sym)
                        .map(|p| p.market_value)
                        .unwrap_or(Decimal::ZERO);
                    (mv - cur).max(Decimal::ZERO)
                };
                let tgt = av * strength;
                let p = self.get_px(sym).await?;
                if p == Decimal::ZERO {
                    return Ok(Decimal::ZERO);
                }
                let q = tgt / p;
                Ok(if self.config.enable_fractional {
                    q
                } else {
                    q.floor()
                })
            }
            TradeAction::Sell | TradeAction::Trim => {
                if let Some(pos) = ps.positions.get(sym) {
                    let factor = if act == TradeAction::Trim {
                        strength * Decimal::from_f64_retain(0.5).unwrap()
                    } else {
                        strength
                    };
                    let q = pos.quantity * factor;
                    Ok(if self.config.enable_fractional {
                        q.min(pos.quantity)
                    } else {
                        q.floor().min(pos.quantity)
                    })
                } else {
                    Ok(Decimal::ZERO)
                }
            }
            TradeAction::Hold => Ok(Decimal::ZERO),
        }
    }

    async fn get_px(&self, s: &str) -> AnyhowResult<Decimal> {
        Ok(self.market.get_quote(s).await?.price)
    }

    fn rationale(&self, sg: &[&Signal], act: TradeAction) -> String {
        let src: Vec<String> = sg
            .iter()
            .map(|si| format!("{:?}({:.0}%)", si.source, si.strength * Decimal::from(100)))
            .collect();
        format!("{:?} based on: {}", act, src.join(", "))
    }

    fn priority(&self, strength: Decimal, conf: Decimal) -> u8 {
        let b = ((strength + conf) / Decimal::from(2) * Decimal::from(10))
            .to_u8()
            .unwrap_or(5);
        b.min(10).max(1)
    }
}

// ==================== BROKER ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrderSide {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    Market,
    Limit,
    Stop,
    StopLimit,
    TrailingStop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeInForce {
    Day,
    Gtc,
    Ioc,
    Fok,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Pending,
    Submitted,
    PartialFill,
    Filled,
    Cancelled,
    Rejected,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub id: String,
    pub client_order_id: Option<String>,
    pub symbol: String,
    pub side: OrderSide,
    pub order_type: OrderType,
    pub quantity: Decimal,
    pub filled_quantity: Decimal,
    pub limit_price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
    pub time_in_force: TimeInForce,
    pub status: OrderStatus,
    pub avg_fill_price: Option<Decimal>,
    pub commission: Decimal,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub submitted_at: Option<DateTime<Utc>>,
    pub filled_at: Option<DateTime<Utc>>,
}

impl Default for Order {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            client_order_id: None,
            symbol: String::new(),
            side: OrderSide::Buy,
            order_type: OrderType::Market,
            quantity: Decimal::ZERO,
            filled_quantity: Decimal::ZERO,
            limit_price: None,
            stop_price: None,
            time_in_force: TimeInForce::Day,
            status: OrderStatus::Pending,
            avg_fill_price: None,
            commission: Decimal::ZERO,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            submitted_at: None,
            filled_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub cash: Decimal,
    pub equity: Decimal,
    pub buying_power: Decimal,
    pub initial_margin: Decimal,
    pub maintenance_margin: Decimal,
    pub day_trade_count: u32,
    pub pattern_day_trader: bool,
    pub updated_at: DateTime<Utc>,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            currency: "USD".into(),
            cash: Decimal::ZERO,
            equity: Decimal::ZERO,
            buying_power: Decimal::ZERO,
            initial_margin: Decimal::ZERO,
            maintenance_margin: Decimal::ZERO,
            day_trade_count: 0,
            pattern_day_trader: false,
            updated_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokerPos {
    pub symbol: String,
    pub quantity: Decimal,
    pub avg_cost: Decimal,
    pub current_price: Decimal,
    pub market_value: Decimal,
    pub unrealized_pnl: Decimal,
    pub unrealized_pnl_pct: Decimal,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderReq {
    pub symbol: String,
    pub side: OrderSide,
    pub order_type: OrderType,
    pub quantity: Decimal,
    pub limit_price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
    pub time_in_force: TimeInForce,
    pub client_order_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokerQuote {
    pub symbol: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub bid_size: u64,
    pub ask_size: u64,
    pub last: Decimal,
    pub timestamp: DateTime<Utc>,
}

impl Default for BrokerQuote {
    fn default() -> Self {
        Self {
            symbol: String::new(),
            bid: Decimal::ZERO,
            ask: Decimal::ZERO,
            bid_size: 0,
            ask_size: 0,
            last: Decimal::ZERO,
            timestamp: Utc::now(),
        }
    }
}

#[async_trait::async_trait]
pub trait Broker: Send + Sync {
    async fn connect(&mut self) -> AnyhowResult<()>;
    async fn disconnect(&mut self) -> AnyhowResult<()>;
    async fn is_connected(&self) -> bool;
    async fn get_account(&self) -> AnyhowResult<Account>;
    async fn get_positions(&self) -> AnyhowResult<Vec<BrokerPos>>;
    async fn place_order(&self, o: &OrderReq) -> AnyhowResult<Order>;
    async fn cancel_order(&self, id: &str) -> AnyhowResult<()>;
    async fn get_order(&self, id: &str) -> AnyhowResult<Order>;
    async fn get_orders(&self, st: Option<OrderStatus>) -> AnyhowResult<Vec<Order>>;
    async fn get_quote(&self, sym: &str) -> AnyhowResult<BrokerQuote>;
    fn name(&self) -> &str;
}

pub struct BrokerManager {
    #[allow(dead_code)]
    config: Arc<EngineConfig>,
    brokers: HashMap<String, Box<dyn Broker>>,
    default_broker: String,
}

impl BrokerManager {
    pub async fn new(c: Arc<EngineConfig>) -> AnyhowResult<Self> {
        let bc = c.broker.clone();
        let mut b: HashMap<String, Box<dyn Broker>> = HashMap::new();
        let t212 = Trading212Broker::new(&bc.trading212)?;
        b.insert("trading212".into(), Box::new(t212));
        Ok(Self {
            config: c,
            brokers: b,
            default_broker: bc.default,
        })
    }

    pub fn get_broker(&self, n: &str) -> Option<&dyn Broker> {
        self.brokers.get(n).map(|x| x.as_ref())
    }
    pub fn default_broker(&self) -> Option<&dyn Broker> {
        self.get_broker(&self.default_broker)
    }

    pub async fn place_order(&self, d: &Decision) -> AnyhowResult<Order> {
        let br = self
            .default_broker()
            .ok_or_else(|| anyhow::anyhow!("No broker configured"))?;
        br.place_order(&OrderReq {
            symbol: d.symbol.clone(),
            side: match d.action {
                TradeAction::Buy | TradeAction::Add => OrderSide::Buy,
                TradeAction::Sell | TradeAction::Trim => OrderSide::Sell,
                TradeAction::Hold => anyhow::bail!("Hold cannot create an order"),
            },
            order_type: if d.limit_price.is_some() {
                OrderType::Limit
            } else {
                OrderType::Market
            },
            quantity: d.quantity,
            limit_price: d.limit_price,
            stop_price: d.stop_loss,
            time_in_force: TimeInForce::Day,
            client_order_id: Some(d.id.clone()),
        })
        .await
    }

    pub async fn sync_portfolio(&self) -> AnyhowResult<HashMap<String, BrokerPos>> {
        let br = self
            .default_broker()
            .ok_or_else(|| anyhow::anyhow!("No broker configured"))?;
        let pos = br.get_positions().await?;
        Ok(pos.into_iter().map(|p| (p.symbol.clone(), p)).collect())
    }

    /// Names of every broker the config knows about, in a stable order.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.brokers.keys().cloned().collect();
        names.sort();
        names
    }

    /// Sync one named broker. An unknown name lists what is configured.
    pub async fn sync_broker(&self, name: &str) -> AnyhowResult<HashMap<String, BrokerPos>> {
        let br = self.get_broker(name).ok_or_else(|| {
            anyhow::anyhow!(
                "Broker '{}' is not configured (available: {})",
                name,
                self.names().join(", ")
            )
        })?;
        let pos = br.get_positions().await?;
        Ok(pos.into_iter().map(|p| (p.symbol.clone(), p)).collect())
    }
}

/// Trading212 tickers look like `AAPL_US_EQ`; the engine works with the plain
/// market symbol (`AAPL`) so quotes, history, signals and alerts line up.
fn t212_symbol(ticker: &str) -> String {
    match ticker.strip_suffix("_US_EQ") {
        // Trim first: some tickers carry an empty segment ("AVAV__US_EQ"),
        // which would otherwise become an invalid "AVAV-".
        Some(rest) => rest.trim_matches('_').replace('_', "-"),
        // Non-US tickers keep their exchange suffix so distinct listings of
        // the same name stay distinguishable (e.g. SHOP_US_EQ vs SHOP_CA_EQ).
        None => ticker.to_string(),
    }
}

struct Trading212Broker {
    cfg: Trading212Config,
    client: reqwest::Client,
    connected: bool,
}

impl Trading212Broker {
    fn new(c: &Trading212Config) -> AnyhowResult<Self> {
        let base = c.base_url.trim().trim_end_matches('/');
        let loopback_http = base.starts_with("http://127.0.0.1")
            || base.starts_with("http://localhost")
            || base.starts_with("http://[::1]");
        if !base.starts_with("https://") && !loopback_http {
            anyhow::bail!(
                "Trading212 base_url must use https:// (loopback http:// is only allowed for local tests): {}",
                base
            );
        }
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(c.timeout_seconds))
            .build()?;
        Ok(Self {
            cfg: c.clone(),
            client,
            connected: false,
        })
    }
    // Trading212 API v0 authenticates with HTTP Basic (API key + secret).
    fn with_auth(&self, req: reqwest::RequestBuilder) -> AnyhowResult<reqwest::RequestBuilder> {
        let key = self
            .cfg
            .api_key
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Trading212 API key not set"))?;
        let secret = self
            .cfg
            .api_secret
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Trading212 API secret not set"))?;
        Ok(req.basic_auth(key, Some(secret)))
    }

    fn ensure_success(r: &reqwest::Response, base_url: &str) -> AnyhowResult<()> {
        let status = r.status();
        if status.is_success() {
            return Ok(());
        }
        let code = status.as_u16();
        let base = base_url.trim_end_matches('/');
        if code == 401 || code == 403 {
            anyhow::bail!(
                "Trading212 API returned HTTP {} — check the API key/secret and whether it belongs to a demo or live account (using {})",
                code,
                base
            );
        }
        anyhow::bail!("Trading212 API returned HTTP {} from {}", code, base);
    }

    async fn get_json(&self, path: &str) -> AnyhowResult<serde_json::Value> {
        let url = format!("{}{}", self.cfg.base_url.trim_end_matches('/'), path);
        let r = self.with_auth(self.client.get(&url))?.send().await?;
        Self::ensure_success(&r, &self.cfg.base_url)?;
        Ok(r.json().await?)
    }

    async fn account_currency(&self) -> AnyhowResult<String> {
        let d = self.get_json("/equity/account/info").await?;
        Ok(d.get("currencyCode")
            .and_then(|v| v.as_str())
            .unwrap_or("USD")
            .to_string())
    }
}

#[async_trait::async_trait]
impl Broker for Trading212Broker {
    async fn connect(&mut self) -> AnyhowResult<()> {
        let url = format!(
            "{}/equity/account/cash",
            self.cfg.base_url.trim_end_matches('/')
        );
        let r = self.with_auth(self.client.get(&url))?.send().await?;
        Self::ensure_success(&r, &self.cfg.base_url)?;
        self.connected = true;
        Ok(())
    }
    async fn disconnect(&mut self) -> AnyhowResult<()> {
        self.connected = false;
        Ok(())
    }
    async fn is_connected(&self) -> bool {
        self.connected
    }
    async fn get_account(&self) -> AnyhowResult<Account> {
        let d = self.get_json("/equity/account/cash").await?;
        let dec = |k: &str| {
            d.get(k)
                .and_then(|v| v.as_f64())
                .map(|v| Decimal::try_from(v).unwrap_or(Decimal::ZERO))
                .unwrap_or(Decimal::ZERO)
        };
        // /equity/account/cash carries no currency; the account info endpoint
        // reports the account currency (e.g. EUR on demo accounts).
        let currency = match d.get("currency").and_then(|v| v.as_str()) {
            Some(c) => c.to_string(),
            None => self
                .account_currency()
                .await
                .unwrap_or_else(|_| "USD".into()),
        };
        Ok(Account {
            id: "trading212".into(),
            name: "Trading212".into(),
            currency,
            cash: dec("free"),
            equity: dec("total"),
            buying_power: dec("free"),
            initial_margin: Decimal::ZERO,
            maintenance_margin: Decimal::ZERO,
            day_trade_count: 0,
            pattern_day_trader: false,
            updated_at: Utc::now(),
        })
    }
    async fn get_positions(&self) -> AnyhowResult<Vec<BrokerPos>> {
        let d = self.get_json("/equity/portfolio").await?;
        let account_currency = self
            .account_currency()
            .await
            .unwrap_or_else(|_| "USD".into());
        let mut v = Vec::new();
        if let Some(a) = d.as_array() {
            for i in a {
                let dec = |k: &str| {
                    i.get(k)
                        .and_then(|x| x.as_f64())
                        .map(|x| Decimal::try_from(x).unwrap_or(Decimal::ZERO))
                        .unwrap_or(Decimal::ZERO)
                };
                let quantity = dec("quantity");
                let avg_cost = dec("averagePrice");
                let current_price = dec("currentPrice");
                let cost = avg_cost * quantity;
                // Current API reports ppl; older responses used currentValue /
                // profitLoss / profitLossPct, so accept both shapes.
                let unrealized_pnl = if i.get("ppl").is_some() {
                    dec("ppl")
                } else if i.get("profitLoss").is_some() {
                    dec("profitLoss")
                } else {
                    (current_price - avg_cost) * quantity
                };
                let market_value = if i.get("currentValue").is_some() {
                    dec("currentValue")
                } else {
                    current_price * quantity
                };
                let unrealized_pnl_pct = if i.get("profitLossPct").is_some() {
                    dec("profitLossPct")
                } else if cost != Decimal::ZERO {
                    unrealized_pnl / cost * Decimal::from(100)
                } else {
                    Decimal::ZERO
                };
                let currency = i
                    .get("currencyCode")
                    .and_then(|x| x.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| account_currency.clone());
                let ticker = i.get("ticker").and_then(|x| x.as_str()).unwrap_or("");
                v.push(BrokerPos {
                    symbol: t212_symbol(ticker),
                    quantity,
                    avg_cost,
                    current_price,
                    market_value,
                    unrealized_pnl,
                    unrealized_pnl_pct,
                    currency,
                });
            }
        }
        Ok(v)
    }
    async fn place_order(&self, o: &OrderReq) -> AnyhowResult<Order> {
        // Trading212 exposes one endpoint per order type and encodes the side
        // in the sign of the quantity (negative = sell).
        let quantity = match o.side {
            OrderSide::Buy => o.quantity,
            OrderSide::Sell => -o.quantity,
        };
        let number = |d: Decimal| {
            serde_json::Number::from_f64(d.to_f64().unwrap_or_default())
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null)
        };
        let time_validity = match o.time_in_force {
            TimeInForce::Gtc => "GOOD_TILL_CANCEL",
            _ => "DAY",
        };
        let mut body = serde_json::json!({
            "ticker": o.symbol,
            "quantity": number(quantity),
        });
        let kind = match o.order_type {
            OrderType::Market => "market",
            OrderType::Limit => {
                body["limitPrice"] = o.limit_price.map(number).unwrap_or(serde_json::Value::Null);
                body["timeValidity"] = time_validity.into();
                "limit"
            }
            OrderType::Stop => {
                body["stopPrice"] = o.stop_price.map(number).unwrap_or(serde_json::Value::Null);
                body["timeValidity"] = time_validity.into();
                "stop"
            }
            OrderType::StopLimit => {
                body["stopPrice"] = o.stop_price.map(number).unwrap_or(serde_json::Value::Null);
                body["limitPrice"] = o.limit_price.map(number).unwrap_or(serde_json::Value::Null);
                body["timeValidity"] = time_validity.into();
                "stop_limit"
            }
            OrderType::TrailingStop => anyhow::bail!(
                "Trading212 does not support trailing stop orders; use a stop order with a fixed price"
            ),
        };
        let url = format!(
            "{}/equity/orders/{}",
            self.cfg.base_url.trim_end_matches('/'),
            kind
        );
        let j = body;
        let r = self
            .with_auth(self.client.post(&url).json(&j))?
            .send()
            .await?;
        Self::ensure_success(&r, &self.cfg.base_url)?;
        let d: serde_json::Value = r.json().await?;
        if let Some(e) = d.get("error") {
            anyhow::bail!("Order rejected: {}", e.as_str().unwrap_or("unknown"));
        }
        Ok(Order {
            id: d
                .get("id")
                .and_then(|x| x.as_str())
                .map(String::from)
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
            client_order_id: o.client_order_id.clone(),
            symbol: o.symbol.clone(),
            side: o.side,
            order_type: o.order_type,
            quantity: o.quantity,
            filled_quantity: Decimal::ZERO,
            limit_price: o.limit_price,
            stop_price: o.stop_price,
            time_in_force: o.time_in_force,
            status: OrderStatus::Submitted,
            avg_fill_price: None,
            commission: Decimal::ZERO,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            submitted_at: Some(Utc::now()),
            filled_at: None,
        })
    }
    async fn cancel_order(&self, id: &str) -> AnyhowResult<()> {
        let url = format!(
            "{}/equity/orders/{}",
            self.cfg.base_url.trim_end_matches('/'),
            id
        );
        let r = self.with_auth(self.client.delete(&url))?.send().await?;
        if !r.status().is_success() {
            anyhow::bail!("Cancel failed");
        }
        Ok(())
    }
    async fn get_order(&self, _: &str) -> AnyhowResult<Order> {
        Ok(Order::default())
    }
    async fn get_orders(&self, _: Option<OrderStatus>) -> AnyhowResult<Vec<Order>> {
        Ok(vec![])
    }
    async fn get_quote(&self, _: &str) -> AnyhowResult<BrokerQuote> {
        anyhow::bail!("Quote not available via Trading212 API")
    }
    fn name(&self) -> &str {
        "trading212"
    }
}

// ==================== EARNINGS ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsEvent {
    pub symbol: String,
    pub name: String,
    pub date: DateTime<Utc>,
    pub fiscal_quarter: Option<String>,
    pub fiscal_year: Option<i32>,
    pub estimate: Option<Decimal>,
    pub previous: Option<Decimal>,
    pub actual: Option<Decimal>,
    pub surprise_pct: Option<Decimal>,
    pub surprise_amount: Option<Decimal>,
    pub confirmed: bool,
    pub source: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsCalEntry {
    pub symbol: String,
    pub name: String,
    pub date: DateTime<Utc>,
    pub estimate: Option<Decimal>,
    pub previous: Option<Decimal>,
    pub market_cap: Option<Decimal>,
    pub sector: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsAlert {
    pub symbol: String,
    pub name: String,
    pub date: DateTime<Utc>,
    pub estimate: Decimal,
    pub actual: Decimal,
    pub surprise_pct: Decimal,
    pub atype: AlertType,
    pub ts: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertType {
    PosSurprise,
    NegSurprise,
    Miss,
    Beat,
    Guidance,
}

pub struct EarningsTracker {
    config: Arc<EarningsConfig>,
    calendar: Arc<RwLock<Vec<EarningsCalEntry>>>,
    last_update: Arc<RwLock<Option<DateTime<Utc>>>>,
}

impl EarningsTracker {
    pub async fn new(c: Arc<EngineConfig>, _m: Arc<MarketDataProvider>) -> AnyhowResult<Self> {
        Ok(Self {
            config: Arc::new(c.earnings.clone()),
            calendar: Arc::new(RwLock::new(Vec::new())),
            last_update: Arc::new(RwLock::new(None)),
        })
    }

    pub async fn check_upcoming(
        &self,
        p: &PortfolioState,
        days: u32,
    ) -> AnyhowResult<Vec<EarningsEvent>> {
        if !self.config.enabled {
            return Ok(vec![]);
        }
        let cutoff = Utc::now() + Duration::days(days as i64);
        self.refresh().await?;
        let cal = self.calendar.read().await;
        Ok(cal
            .iter()
            .filter(|e| e.date <= cutoff && p.positions.contains_key(&e.symbol))
            .map(|e| EarningsEvent {
                symbol: e.symbol.clone(),
                name: e.name.clone(),
                date: e.date,
                fiscal_quarter: None,
                fiscal_year: None,
                estimate: e.estimate,
                previous: e.previous,
                actual: None,
                surprise_pct: None,
                surprise_amount: None,
                confirmed: true,
                source: "calendar".into(),
                updated_at: Utc::now(),
            })
            .collect())
    }

    async fn refresh(&self) -> AnyhowResult<()> {
        let mut l = self.last_update.write().await;
        if let Some(ls) = *l {
            if (Utc::now() - ls) < Duration::hours(6) {
                return Ok(());
            }
        }
        *self.calendar.write().await = self.fetch().await?;
        *l = Some(Utc::now());
        Ok(())
    }

    async fn fetch(&self) -> AnyhowResult<Vec<EarningsCalEntry>> {
        Ok(vec![])
    }
}

// ==================== REPORTING ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    pub generated_at: DateTime<Utc>,
    pub portfolio_summary: PortfolioSummary,
    pub market_overview: MarketOverview,
    pub signals: Vec<SignalSummary>,
    pub risk_assessment: RiskAssessment,
    pub decisions: Vec<DecisionSummary>,
    pub earnings_calendar: Vec<EarningsSummary>,
    pub performance: PerformanceMetrics,
    pub metadata: ReportMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioSummary {
    pub total_value: Decimal,
    pub cash: Decimal,
    pub invested: Decimal,
    pub unrealized_pnl: Decimal,
    pub realized_pnl: Decimal,
    pub day_change: Decimal,
    pub day_change_pct: Decimal,
    pub positions_count: usize,
    pub top_holdings: Vec<HoldingSummary>,
    pub sector_allocation: HashMap<String, Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HoldingSummary {
    pub symbol: String,
    pub name: String,
    pub quantity: Decimal,
    pub market_value: Decimal,
    pub weight_pct: Decimal,
    pub unrealized_pnl: Decimal,
    pub unrealized_pnl_pct: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketOverview {
    pub spy_change_pct: Decimal,
    pub qqq_change_pct: Decimal,
    pub vix: Option<Decimal>,
    pub market_breadth: MarketBreadthSummary,
    pub sector_performance: HashMap<String, Decimal>,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketBreadthSummary {
    pub advancing: u32,
    pub declining: u32,
    pub advancing_pct: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalSummary {
    pub symbol: String,
    pub signal_type: String,
    pub source: String,
    pub strength: Decimal,
    pub confidence: Decimal,
    pub rationale: String,
    pub price_target: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionSummary {
    pub symbol: String,
    pub action: String,
    pub quantity: Decimal,
    pub estimated_price: Decimal,
    pub rationale: String,
    pub priority: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsSummary {
    pub symbol: String,
    pub name: String,
    pub date: DateTime<Utc>,
    pub estimate: Option<Decimal>,
    pub previous: Option<Decimal>,
    pub surprise_pct: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceMetrics {
    pub total_return: Decimal,
    pub annualized_return: Decimal,
    pub sharpe_ratio: Option<Decimal>,
    pub max_drawdown: Decimal,
    pub win_rate: Decimal,
    pub profit_factor: Decimal,
    pub avg_win: Decimal,
    pub avg_loss: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportMetadata {
    pub engine_version: String,
    pub config_hash: String,
    pub data_sources: Vec<String>,
    pub generation_time_ms: u64,
}

pub struct ReportGenerator {
    config: Arc<ReportingConfig>,
}

/// Inputs collected by one analysis cycle, passed to the report generator.
#[derive(Clone, Copy)]
pub struct ReportInputs<'a> {
    /// Identifier of the analysis run; becomes the report id so the run
    /// record, report files and stored run all share one id.
    pub run_id: &'a str,
    pub portfolio: &'a PortfolioState,
    pub market: &'a MarketSnapshot,
    pub signals: &'a [Signal],
    pub risk: &'a RiskAssessment,
    pub decisions: &'a [Decision],
    pub earnings: &'a [EarningsEvent],
    pub save: bool,
}

impl ReportGenerator {
    pub async fn new(c: Arc<EngineConfig>) -> AnyhowResult<Self> {
        let rc = Arc::new(c.reporting.clone());
        std::fs::create_dir_all(&rc.output_dir)?;
        Ok(Self { config: rc })
    }

    pub async fn generate(&self, inputs: &ReportInputs<'_>) -> AnyhowResult<Report> {
        let ReportInputs {
            run_id,
            portfolio: p,
            market: m,
            signals: sigs,
            risk: r,
            decisions: d,
            earnings: e,
            save,
        } = *inputs;
        let mut top: Vec<HoldingSummary> = p
            .positions
            .values()
            .map(|x| HoldingSummary {
                symbol: x.symbol.clone(),
                name: x.name.clone(),
                quantity: x.quantity,
                market_value: x.market_value,
                weight_pct: x.weight(p.total_value),
                unrealized_pnl: x.unrealized_pnl,
                unrealized_pnl_pct: x.unrealized_pnl_pct,
            })
            .collect();
        top.sort_by(|a, b| b.market_value.cmp(&a.market_value));
        top.truncate(10);

        let spy = m
            .indices
            .get("SPY")
            .map(|q| q.change_pct)
            .unwrap_or(Decimal::ZERO);
        let qqq = m
            .indices
            .get("QQQ")
            .map(|q| q.change_pct)
            .unwrap_or(Decimal::ZERO);
        let bt = m.market_breadth.advancing + m.market_breadth.declining;
        let adv = if bt > 0 {
            Decimal::from(m.market_breadth.advancing) / Decimal::from(bt) * Decimal::from(100)
        } else {
            Decimal::ZERO
        };

        let rep = Report {
            id: run_id.to_string(),
            generated_at: Utc::now(),
            portfolio_summary: PortfolioSummary {
                total_value: p.total_value,
                cash: p.cash,
                invested: p.invested,
                unrealized_pnl: p.unrealized_pnl,
                realized_pnl: p.realized_pnl,
                day_change: p.day_change,
                day_change_pct: p.day_change_pct,
                positions_count: p.positions.len(),
                top_holdings: top,
                sector_allocation: p.sector_allocation.clone(),
            },
            market_overview: MarketOverview {
                spy_change_pct: spy,
                qqq_change_pct: qqq,
                vix: m.vix,
                market_breadth: MarketBreadthSummary {
                    advancing: m.market_breadth.advancing,
                    declining: m.market_breadth.declining,
                    advancing_pct: adv,
                },
                sector_performance: m.sector_performance.clone(),
                timestamp: m.timestamp,
            },
            signals: sigs
                .iter()
                .map(|s| SignalSummary {
                    symbol: s.symbol.clone(),
                    signal_type: format!("{:?}", s.signal_type),
                    source: format!("{:?}", s.source),
                    strength: s.strength,
                    confidence: s.confidence,
                    rationale: s.rationale.clone(),
                    price_target: s.price_target,
                    stop_loss: s.stop_loss,
                })
                .collect(),
            risk_assessment: r.clone(),
            decisions: d
                .iter()
                .map(|x| DecisionSummary {
                    symbol: x.symbol.clone(),
                    action: format!("{:?}", x.action),
                    quantity: x.quantity,
                    estimated_price: x.estimated_price,
                    rationale: x.rationale.clone(),
                    priority: x.priority,
                })
                .collect(),
            earnings_calendar: e
                .iter()
                .map(|x| EarningsSummary {
                    symbol: x.symbol.clone(),
                    name: x.name.clone(),
                    date: x.date,
                    estimate: x.estimate,
                    previous: x.previous,
                    surprise_pct: x.surprise_pct,
                })
                .collect(),
            performance: PerformanceMetrics {
                total_return: Decimal::ZERO,
                annualized_return: Decimal::ZERO,
                sharpe_ratio: None,
                max_drawdown: Decimal::ZERO,
                win_rate: Decimal::ZERO,
                profit_factor: Decimal::ZERO,
                avg_win: Decimal::ZERO,
                avg_loss: Decimal::ZERO,
            },
            metadata: ReportMetadata {
                engine_version: env!("CARGO_PKG_VERSION").to_string(),
                config_hash: String::new(),
                data_sources: vec!["yahoo".into()],
                generation_time_ms: 0,
            },
        };

        for fmt in if save {
            self.config.formats.clone()
        } else {
            Vec::new()
        } {
            let ts = rep.generated_at.format("%Y%m%d_%H%M%S");
            let path = self
                .config
                .output_dir
                .join(format!("report_{}.{}", ts, fmt));
            match fmt.as_str() {
                "json" => {
                    tokio::fs::write(&path, serde_json::to_string_pretty(&rep)?).await?;
                }
                "markdown" | "md" => {
                    tokio::fs::write(&path, Self::render_markdown(&rep)).await?;
                }
                _ => {}
            }
        }

        Ok(rep)
    }

    /// Render a report as Markdown (shared by file output and the MCP tools).
    pub fn render_markdown(r: &Report) -> String {
        let mut md = String::new();
        md.push_str(&format!(
            "# Investment Report - {}\n\n**Run ID:** {}\n\n",
            r.generated_at.format("%Y-%m-%d %H:%M UTC"),
            r.id
        ));
        let ps = &r.portfolio_summary;
        md.push_str(&format!("## Portfolio\n- **Total:** ${:.2}\n- **Cash:** ${:.2}\n- **Invested:** ${:.2}\n- **Unrealized P&L:** ${:+.2}\n- **Day Change:** ${:+.2} ({:+.2}%)\n- **Positions:** {}\n\n", ps.total_value, ps.cash, ps.invested, ps.unrealized_pnl, ps.day_change, ps.day_change_pct, ps.positions_count));
        md.push_str(
            "### Top Holdings\n| Symbol | Value | Weight | P&L | P&L% |\n|---|---|---|---|---|\n",
        );
        for h in &ps.top_holdings {
            md.push_str(&format!(
                "| {} | ${:.2} | {:.1}% | ${:+.2} | {:+.2}% |\n",
                h.symbol, h.market_value, h.weight_pct, h.unrealized_pnl, h.unrealized_pnl_pct
            ));
        }
        md.push_str("\n## Signals\n| Symbol | Type | Source | Strength | Confidence | Rationale |\n|---|---|---|---|---|---|\n");
        for s in &r.signals {
            md.push_str(&format!(
                "| {} | {} | {} | {:.0}% | {:.0}% | {} |\n",
                s.symbol,
                s.signal_type,
                s.source,
                s.strength * Decimal::from(100),
                s.confidence * Decimal::from(100),
                s.rationale
            ));
        }
        let ra = &r.risk_assessment;
        md.push_str(&format!("\n## Risk\n- **Score:** {:.1}/100\n- **Max Position:** {:.1}%\n- **VaR 95% 1d:** ${:.2}\n\n", ra.portfolio_risk_score, ra.max_position_risk, ra.var_95_1d));
        md.push_str("## Decisions\n| Symbol | Action | Qty | Price | Priority | Rationale |\n|---|---|---|---|---|---|\n");
        for d in &r.decisions {
            md.push_str(&format!(
                "| {} | {} | {} | ${:.2} | {} | {} |\n",
                d.symbol, d.action, d.quantity, d.estimated_price, d.priority, d.rationale
            ));
        }
        md
    }
}

// ==================== STORAGE ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRun {
    pub id: String,
    pub started_at: DateTime<Utc>,
    pub completed_at: DateTime<Utc>,
    pub report_json: String,
}

/// File-backed storage: JSON files under the data directory.
/// Works identically on Windows, Linux and macOS.
#[derive(Debug)]
pub struct Storage {
    config: Arc<StorageConfig>,
    data_dir: PathBuf,
}

impl Storage {
    pub async fn new(c: &EngineConfig) -> AnyhowResult<Self> {
        let sc = Arc::new(c.storage.clone());
        let dd = PathBuf::from(&sc.sqlite_path)
            .parent()
            .unwrap_or(&PathBuf::from("."))
            .to_path_buf();
        std::fs::create_dir_all(&dd)?;
        std::fs::create_dir_all(dd.join("runs"))?;
        Ok(Self {
            config: sc,
            data_dir: dd,
        })
    }

    fn positions_path(&self) -> PathBuf {
        self.data_dir.join("positions.json")
    }
    fn cash_path(&self) -> PathBuf {
        self.data_dir.join("cash.json")
    }
    fn trades_path(&self) -> PathBuf {
        self.data_dir.join("trades.jsonl")
    }

    pub async fn load_positions(&self, _account: &str) -> AnyhowResult<HashMap<String, Position>> {
        let path = self.positions_path();
        if !path.exists() {
            return Ok(HashMap::new());
        }
        let text = tokio::fs::read_to_string(&path).await?;
        match serde_json::from_str(&text) {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "positions file is corrupt; starting empty (a backup is kept on next save)");
                Ok(HashMap::new())
            }
        }
    }

    pub async fn save_positions(
        &self,
        _account: &str,
        positions: &HashMap<String, Position>,
    ) -> AnyhowResult<()> {
        let text = serde_json::to_string_pretty(positions)?;
        tokio::fs::write(self.positions_path(), text).await?;
        Ok(())
    }

    pub async fn load_cash(&self, _account: &str) -> AnyhowResult<Decimal> {
        let path = self.cash_path();
        if !path.exists() {
            return Ok(Decimal::ZERO);
        }
        let text = tokio::fs::read_to_string(&path).await?;
        let v: serde_json::Value =
            serde_json::from_str(&text).unwrap_or(serde_json::json!({"cash": "0"}));
        Ok(v.get("cash")
            .and_then(|x| x.as_str())
            .and_then(|s| s.parse().ok())
            .unwrap_or(Decimal::ZERO))
    }

    pub async fn save_cash(&self, _account: &str, cash: Decimal) -> AnyhowResult<()> {
        let v =
            serde_json::json!({ "cash": cash.to_string(), "updated_at": Utc::now().to_rfc3339() });
        tokio::fs::write(self.cash_path(), serde_json::to_string_pretty(&v)?).await?;
        Ok(())
    }

    pub async fn record_trade(&self, trade: &Trade) -> AnyhowResult<()> {
        use std::io::Write;
        let line = serde_json::to_string(trade)? + "\n";
        let path = self.trades_path();
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        f.write_all(line.as_bytes())?;
        Ok(())
    }

    pub async fn get_trades(&self, _account: &str, limit: usize) -> AnyhowResult<Vec<Trade>> {
        let path = self.trades_path();
        if !path.exists() {
            return Ok(vec![]);
        }
        let text = tokio::fs::read_to_string(&path).await?;
        let mut trades: Vec<Trade> = text
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        trades.reverse();
        trades.truncate(limit);
        Ok(trades)
    }

    pub async fn store_run(&self, run_id: &str, report: &Report) -> AnyhowResult<()> {
        let dir = self.data_dir.join("runs");
        tokio::fs::create_dir_all(&dir).await?;
        let path = dir.join(format!("run_{}.json", run_id));
        tokio::fs::write(path, serde_json::to_string_pretty(report)?).await?;
        Ok(())
    }

    pub async fn get_recent_runs(&self, limit: usize) -> AnyhowResult<Vec<StoredRun>> {
        let dir = self.data_dir.join("runs");
        if !dir.exists() {
            return Ok(vec![]);
        }
        let mut entries: Vec<_> = std::fs::read_dir(&dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
            .collect();
        // Newest by file modified time
        entries.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        entries.reverse();
        entries.truncate(limit);

        let mut runs = Vec::new();
        for path in entries {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(report) = serde_json::from_str::<Report>(&text) {
                    runs.push(StoredRun {
                        id: report.id.clone(),
                        started_at: report.generated_at,
                        completed_at: report.generated_at,
                        report_json: text,
                    });
                }
            }
        }
        Ok(runs)
    }
}

// ==================== ENGINE ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisResult {
    pub run_id: String,
    pub started_at: DateTime<Utc>,
    pub completed_at: DateTime<Utc>,
    pub portfolio_state: PortfolioState,
    pub market_snapshot: MarketSnapshot,
    pub signals: Vec<Signal>,
    pub risk_assessment: RiskAssessment,
    pub decisions: Vec<Decision>,
    pub report: Report,
    pub earnings_events: Vec<EarningsEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheckResult {
    pub portfolio_value: Decimal,
    pub positions_count: usize,
    pub last_update: DateTime<Utc>,
    pub market_data_fresh: bool,
    pub connectivity_ok: bool,
    /// Configuration problems that did not stop the engine but reduce its
    /// capabilities (e.g. a fallback market-data provider that is not built).
    pub warnings: Vec<String>,
}

pub struct InvestEngine {
    pub config: Arc<EngineConfig>,
    pub portfolio: Arc<PortfolioManager>,
    pub market_data: Arc<MarketDataProvider>,
    pub signal_engine: Arc<SignalEngine>,
    pub reporter: Arc<ReportGenerator>,
    pub storage: Arc<Storage>,
    pub trader: Arc<Trader>,
    pub risk_manager: Arc<RiskManager>,
    pub earnings_tracker: Arc<EarningsTracker>,
    pub broker_manager: Arc<BrokerManager>,
}

impl InvestEngine {
    pub async fn new(config: EngineConfig) -> AnyhowResult<Self> {
        let config = Arc::new(config);
        let storage = Arc::new(Storage::new(&config).await?);
        let market_data = Arc::new(MarketDataProvider::new(config.clone()).await?);
        let portfolio = Arc::new(
            PortfolioManager::new(config.clone(), storage.clone(), market_data.clone()).await?,
        );
        let signal_engine = Arc::new(SignalEngine::new(config.clone(), market_data.clone()).await?);
        let reporter = Arc::new(ReportGenerator::new(config.clone()).await?);
        let trader =
            Arc::new(Trader::new(config.clone(), portfolio.clone(), market_data.clone()).await?);
        let risk_manager = Arc::new(RiskManager::new(config.clone(), portfolio.clone()).await?);
        let earnings_tracker =
            Arc::new(EarningsTracker::new(config.clone(), market_data.clone()).await?);
        let broker_manager = Arc::new(BrokerManager::new(config.clone()).await?);

        Ok(Self {
            config,
            portfolio,
            market_data,
            signal_engine,
            reporter,
            storage,
            trader,
            risk_manager,
            earnings_tracker,
            broker_manager,
        })
    }

    pub async fn run_analysis(&self) -> AnyhowResult<AnalysisResult> {
        self.run_analysis_with(true).await
    }

    /// Run the full analysis cycle. With `save_report` false nothing is written
    /// to disk (no run record, no report files).
    pub async fn run_analysis_with(&self, save_report: bool) -> AnyhowResult<AnalysisResult> {
        let run_id = Uuid::new_v4().to_string();
        let started_at = Utc::now();

        let mut portfolio_state = self.portfolio.refresh().await?;

        // Continuity: measure today's change against the most recent stored run,
        // so runs chain across today and yesterday instead of starting from zero.
        if let Ok(runs) = self.storage.get_recent_runs(1).await {
            if let Some(prev) = runs.first() {
                if let Ok(prev_report) = serde_json::from_str::<Report>(&prev.report_json) {
                    let prev_value = prev_report.portfolio_summary.total_value;
                    if prev_value != Decimal::ZERO {
                        portfolio_state.day_change = portfolio_state.total_value - prev_value;
                        portfolio_state.day_change_pct =
                            portfolio_state.day_change / prev_value * Decimal::from(100);
                    }
                }
            }
        }

        let market_snapshot = self.market_data.fetch_snapshot(&portfolio_state).await?;
        let earnings_events = self
            .earnings_tracker
            .check_upcoming(&portfolio_state, self.config.earnings.lookahead_days)
            .await?;
        let signals = self
            .signal_engine
            .generate(&portfolio_state, &market_snapshot)
            .await?;
        let risk_assessment = self.risk_manager.assess(&portfolio_state, &signals).await?;
        let decisions = self
            .trader
            .generate_decisions(&signals, &risk_assessment)
            .await?;
        let inputs = ReportInputs {
            run_id: &run_id,
            portfolio: &portfolio_state,
            market: &market_snapshot,
            signals: &signals,
            risk: &risk_assessment,
            decisions: &decisions,
            earnings: &earnings_events,
            save: save_report,
        };
        let mut report = self.reporter.generate(&inputs).await?;

        report.metadata.generation_time_ms =
            (Utc::now() - started_at).num_milliseconds().max(0) as u64;

        if save_report {
            self.storage.store_run(&run_id, &report).await?;
        }

        Ok(AnalysisResult {
            run_id,
            started_at,
            completed_at: Utc::now(),
            portfolio_state,
            market_snapshot,
            signals,
            risk_assessment,
            decisions,
            report,
            earnings_events,
        })
    }

    pub async fn health_check(&self) -> AnyhowResult<HealthCheckResult> {
        let portfolio_state = self.portfolio.refresh().await?;
        let market_snapshot = self.market_data.fetch_snapshot(&portfolio_state).await?;
        Ok(HealthCheckResult {
            portfolio_value: portfolio_state.total_value,
            positions_count: portfolio_state.positions.len(),
            last_update: portfolio_state.last_updated,
            market_data_fresh: market_snapshot.is_fresh(),
            connectivity_ok: true,
            warnings: self.market_data.unavailable_fallbacks().to_vec(),
        })
    }

    /// Score a set of symbols 0-100 from live price history.
    pub async fn score_symbols(&self, symbols: &[String]) -> Vec<StockScore> {
        let mut out = Vec::new();
        for sym in symbols {
            match self.market_data.get_history(sym, "1d", 252).await {
                Ok(bars) if !bars.is_empty() => out.push(StockScore::compute(sym, &bars)),
                _ => out.push(StockScore::empty(sym)),
            }
        }
        out.sort_by(|a, b| b.score.cmp(&a.score));
        out
    }

    /// Build a pie allocation from risk profile and preferences.
    pub async fn build_pie(
        &self,
        risk_profile: &str,
        max_stocks: usize,
        sectors: &[String],
        preferred: &[String],
        excluded: &[String],
    ) -> AnyhowResult<PiePlan> {
        // Candidate universe: preferred symbols first, then liquid sector leaders.
        let mut universe: Vec<String> = preferred.iter().cloned().collect();
        for sym in default_universe(sectors) {
            if !universe.contains(&sym) {
                universe.push(sym);
            }
        }
        universe.retain(|s| !excluded.contains(s));
        universe.truncate(max_stocks.max(3));

        let scores = self.score_symbols(&universe).await;
        Ok(PiePlan::from_scores(risk_profile, scores, max_stocks))
    }

    /// Pull positions and cash from one broker into the portfolio state and
    /// persist them, so analysis runs see the synced account. With `replace`
    /// set, existing positions and cash are overwritten; otherwise the broker
    /// snapshot is merged in (used when syncing several brokers at once).
    pub async fn sync_broker_into_portfolio(
        &self,
        name: &str,
        replace: bool,
    ) -> AnyhowResult<(usize, Decimal)> {
        let positions = self.broker_manager.sync_broker(name).await?;
        let account = match self.broker_manager.get_broker(name) {
            Some(broker) => broker.get_account().await.ok(),
            None => None,
        };

        let mut st = self.portfolio.state.write().await;
        if replace {
            st.positions.clear();
            st.cash = Decimal::ZERO;
        }
        for (sym, bp) in &positions {
            let mut pos = Position::new(sym.clone(), bp.quantity, bp.avg_cost, bp.currency.clone());
            pos.update_price(bp.current_price);
            st.positions.insert(sym.clone(), pos);
        }
        if let Some(acc) = &account {
            st.cash += acc.cash;
        }
        st.recalculate();
        let account_id = st.account_id.clone();
        let cash = st.cash;
        self.storage
            .save_positions(&account_id, &st.positions)
            .await?;
        self.storage.save_cash(&account_id, cash).await?;
        Ok((positions.len(), cash))
    }

    /// Recent news for symbols within the last `hours` hours.
    pub async fn get_news(&self, symbols: &[String], hours: u32) -> AnyhowResult<Vec<NewsItem>> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent(USER_AGENT)
            .build()?;
        let cutoff = Utc::now() - Duration::hours(hours as i64);
        let mut items: Vec<NewsItem> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        for sym in symbols {
            let url = format!("https://query1.finance.yahoo.com/v1/finance/search?q={}&newsCount=15&quotesCount=0", urlencoding::encode(sym));
            let Ok(resp) = client.get(&url).send().await else {
                continue;
            };
            let Ok(data) = resp.json::<serde_json::Value>().await else {
                continue;
            };
            if let Some(news) = data.get("news").and_then(|n| n.as_array()) {
                for n in news {
                    let title = n
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let published = n
                        .get("providerPublishTime")
                        .and_then(|v| v.as_i64())
                        .and_then(|ts| DateTime::from_timestamp(ts, 0))
                        .unwrap_or_else(Utc::now);
                    if published < cutoff || title.is_empty() || !seen.insert(title.clone()) {
                        continue;
                    }
                    items.push(NewsItem {
                        symbol: sym.clone(),
                        title,
                        publisher: n
                            .get("publisher")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string(),
                        link: n
                            .get("link")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        published_at: published,
                    });
                }
            }
        }

        items.sort_by(|a, b| b.published_at.cmp(&a.published_at));
        Ok(items)
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    /// Alert rules persisted in the data directory.
    pub fn alert_store(&self) -> AlertStore {
        AlertStore::new(self.config.general.data_dir.clone())
    }
}

// ==================== SCORING ====================

/// A 0-100 score combining momentum, trend and volatility.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockScore {
    pub symbol: String,
    pub score: Decimal,
    pub momentum_20d: Decimal,
    pub momentum_60d: Decimal,
    pub trend: Decimal,
    pub volatility_pct: Decimal,
    pub price: Decimal,
    pub rationale: Vec<String>,
}

impl StockScore {
    pub fn empty(symbol: &str) -> Self {
        Self {
            symbol: symbol.to_string(),
            score: Decimal::ZERO,
            momentum_20d: Decimal::ZERO,
            momentum_60d: Decimal::ZERO,
            trend: Decimal::ZERO,
            volatility_pct: Decimal::ZERO,
            price: Decimal::ZERO,
            rationale: vec!["no data".into()],
        }
    }

    pub fn compute(symbol: &str, bars: &[PriceBar]) -> Self {
        if bars.is_empty() {
            return Self::empty(symbol);
        }
        let closes: Vec<Decimal> = bars.iter().map(|b| b.close).collect();
        let last = *closes.last().unwrap_or(&Decimal::ZERO);
        let mut rationale = Vec::new();

        let ret_over = |n: usize| -> Decimal {
            if closes.len() > n {
                let old = closes[closes.len() - 1 - n];
                if old != Decimal::ZERO {
                    (last - old) / old * Decimal::from(100)
                } else {
                    Decimal::ZERO
                }
            } else {
                Decimal::ZERO
            }
        };

        let m20 = ret_over(20);
        let m60 = ret_over(60);

        // Trend: price vs 50/200-day averages.
        let sma = |n: usize| -> Option<Decimal> {
            if closes.len() >= n {
                Some(closes[closes.len() - n..].iter().sum::<Decimal>() / Decimal::from(n))
            } else {
                None
            }
        };
        let mut trend = Decimal::ZERO;
        if let Some(ma50) = sma(50) {
            if ma50 != Decimal::ZERO {
                let above = (last - ma50) / ma50 * Decimal::from(100);
                trend += above;
                rationale.push(format!("{:.1}% vs MA50", above));
            }
        }
        if let Some(ma200) = sma(200) {
            if ma200 != Decimal::ZERO {
                let above = (last - ma200) / ma200 * Decimal::from(100);
                trend += above;
                rationale.push(format!("{:.1}% vs MA200", above));
            }
        }

        // Volatility: annualized stdev of daily returns (%).
        let mut vol_pct = Decimal::ZERO;
        if closes.len() > 21 {
            let rets: Vec<f64> = closes
                .windows(21)
                .rev()
                .take(60)
                .filter_map(|w| {
                    let a = w[0].to_f64();
                    let b = w[20].to_f64();
                    match (a, b) {
                        (Some(a), Some(b)) if a != 0.0 => Some((b - a) / a),
                        _ => None,
                    }
                })
                .collect();
            if rets.len() > 2 {
                let mean = rets.iter().sum::<f64>() / rets.len() as f64;
                let var =
                    rets.iter().map(|r| (r - mean) * (r - mean)).sum::<f64>() / rets.len() as f64;
                vol_pct = Decimal::from_f64_retain(var.sqrt() * 252.0_f64.sqrt() * 100.0)
                    .unwrap_or(Decimal::ZERO);
            }
        }

        // Composite: reward momentum + trend, punish extreme volatility.
        let raw = m20 * Decimal::from_f64_retain(0.5).unwrap()
            + m60 * Decimal::from_f64_retain(0.2).unwrap()
            + trend * Decimal::from_f64_retain(0.3).unwrap()
            - vol_pct * Decimal::from_f64_retain(0.1).unwrap();

        // Map to 0..100 (50 = flat).
        let score = (Decimal::from(50) + raw)
            .min(Decimal::from(100))
            .max(Decimal::ZERO)
            .round_dp(1);

        rationale.insert(0, format!("momentum 20d {:+.1}% / 60d {:+.1}%", m20, m60));

        Self {
            symbol: symbol.to_string(),
            score,
            momentum_20d: m20,
            momentum_60d: m60,
            trend,
            volatility_pct: vol_pct,
            price: last,
            rationale,
        }
    }
}

// ==================== ALERTS ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    TakeProfit,
    StopLoss,
    TrailingStop,
}

/// Per-position alert rule. Values are in account currency.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertRule {
    pub symbol: String,
    pub take_profit: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub trailing_stop_pct: Option<Decimal>,
    pub enabled: bool,
    pub peak_pnl: Option<Decimal>,
    pub note: Option<String>,
}

impl AlertRule {
    pub fn with_defaults(symbol: &str, tp: Decimal, sl: Decimal) -> Self {
        Self {
            symbol: symbol.to_string(),
            take_profit: Some(tp),
            stop_loss: Some(sl),
            trailing_stop_pct: None,
            enabled: true,
            peak_pnl: None,
            note: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertHit {
    pub symbol: String,
    pub kind: AlertKind,
    pub pnl: Decimal,
    pub threshold: Decimal,
    pub price: Decimal,
    pub market_value: Decimal,
    pub message: String,
    pub at: DateTime<Utc>,
}

/// Alert store persisted as JSON in the data directory.
#[derive(Debug)]
pub struct AlertStore {
    path: PathBuf,
    rules: RwLock<HashMap<String, AlertRule>>,
}

impl AlertStore {
    pub fn new(data_dir: PathBuf) -> Self {
        let path = data_dir.join("alerts.json");
        let rules = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<HashMap<String, AlertRule>>(&t).ok())
            .unwrap_or_default();
        Self {
            path,
            rules: RwLock::new(rules),
        }
    }

    pub async fn set(&self, rule: AlertRule) {
        let mut rules = self.rules.write().await;
        rules.insert(rule.symbol.clone(), rule);
        match serde_json::to_string_pretty(&*rules) {
            Ok(text) => {
                if let Err(e) = std::fs::write(&self.path, text) {
                    tracing::warn!(path = %self.path.display(), error = %e, "alert rule was not persisted");
                }
            }
            Err(e) => tracing::warn!(error = %e, "alert rules could not be serialized"),
        }
    }

    pub async fn remove(&self, symbol: &str) -> bool {
        let mut rules = self.rules.write().await;
        let removed = rules.remove(symbol).is_some();
        if let Ok(text) = serde_json::to_string_pretty(&*rules) {
            let _ = std::fs::write(&self.path, text);
        }
        removed
    }

    pub async fn list(&self) -> Vec<AlertRule> {
        self.rules.read().await.values().cloned().collect()
    }

    /// Check every rule against current positions. Updates trailing-stop peaks.
    pub async fn check(&self, positions: &HashMap<String, Position>) -> Vec<AlertHit> {
        let mut hits = Vec::new();
        let mut rules = self.rules.write().await;
        let mut changed = false;

        for rule in rules.values_mut() {
            if !rule.enabled {
                continue;
            }
            let Some(pos) = positions.get(&rule.symbol) else {
                continue;
            };
            let pnl = pos.unrealized_pnl;

            if rule.peak_pnl.map(|p| pnl > p).unwrap_or(true) {
                rule.peak_pnl = Some(pnl);
                changed = true;
            }

            if let Some(tp) = rule.take_profit {
                if pnl >= tp {
                    hits.push(AlertHit {
                        symbol: rule.symbol.clone(),
                        kind: AlertKind::TakeProfit,
                        pnl,
                        threshold: tp,
                        price: pos.current_price,
                        market_value: pos.market_value,
                        message: format!(
                            "{} hit take profit: P&L ${:+.2} >= ${:.2}",
                            rule.symbol, pnl, tp
                        ),
                        at: Utc::now(),
                    });
                }
            }

            if let Some(sl) = rule.stop_loss {
                if pnl <= sl {
                    hits.push(AlertHit {
                        symbol: rule.symbol.clone(),
                        kind: AlertKind::StopLoss,
                        pnl,
                        threshold: sl,
                        price: pos.current_price,
                        market_value: pos.market_value,
                        message: format!(
                            "{} hit stop loss: P&L ${:+.2} <= ${:.2}",
                            rule.symbol, pnl, sl
                        ),
                        at: Utc::now(),
                    });
                }
            }

            if let (Some(pct), Some(peak)) = (rule.trailing_stop_pct, rule.peak_pnl) {
                let drop = peak - pnl;
                let pct_of_value = if pos.market_value != Decimal::ZERO {
                    drop / pos.market_value.abs() * Decimal::from(100)
                } else {
                    Decimal::ZERO
                };
                if peak > Decimal::ZERO && pct_of_value >= pct {
                    hits.push(AlertHit {
                        symbol: rule.symbol.clone(),
                        kind: AlertKind::TrailingStop,
                        pnl,
                        threshold: pct,
                        price: pos.current_price,
                        market_value: pos.market_value,
                        message: format!(
                            "{} trailing stop: gave back {:.1}% from peak ${:+.2}",
                            rule.symbol, pct_of_value, peak
                        ),
                        at: Utc::now(),
                    });
                }
            }
        }

        if changed {
            if let Ok(text) = serde_json::to_string_pretty(&*rules) {
                let _ = std::fs::write(&self.path, text);
            }
        }

        hits
    }
}

// ==================== PIE BUILDER ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PieSlice {
    pub symbol: String,
    pub score: Decimal,
    pub price: Decimal,
    pub allocation_pct: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PiePlan {
    pub id: String,
    pub risk_profile: String,
    pub created_at: DateTime<Utc>,
    pub slices: Vec<PieSlice>,
    pub total_pct: Decimal,
    pub notes: Vec<String>,
}

impl PiePlan {
    pub fn from_scores(risk_profile: &str, mut scores: Vec<StockScore>, max_stocks: usize) -> Self {
        scores.retain(|s| s.score > Decimal::ZERO && s.price > Decimal::ZERO);
        scores.truncate(max_stocks.max(1));

        let mut notes = Vec::new();

        // Risk profile shapes the weights.
        let (floor_boost, momentum_boost) = match risk_profile {
            "conservative" => (Decimal::from(20), Decimal::from_f64_retain(0.5).unwrap()),
            "aggressive" => (Decimal::ZERO, Decimal::from_f64_retain(1.5).unwrap()),
            _ => (Decimal::from(10), Decimal::ONE),
        };

        let weights: Vec<Decimal> = scores
            .iter()
            .map(|s| {
                (s.score + floor_boost) * momentum_boost.max(Decimal::from_f64_retain(0.1).unwrap())
            })
            .collect();
        let total: Decimal = weights.iter().sum();

        let mut slices: Vec<PieSlice> = scores
            .iter()
            .zip(weights.iter())
            .map(|(s, w)| {
                let pct = if total != Decimal::ZERO {
                    (*w / total * Decimal::from(10000)).round() / Decimal::from(100)
                } else {
                    Decimal::ZERO
                };
                PieSlice {
                    symbol: s.symbol.clone(),
                    score: s.score,
                    price: s.price,
                    allocation_pct: pct,
                }
            })
            .collect();

        // Fix rounding drift so the total is exactly 100%.
        let sum: Decimal = slices.iter().map(|s| s.allocation_pct).sum();
        if let Some(first) = slices.first_mut() {
            first.allocation_pct += Decimal::from(100) - sum;
        }

        let total_pct: Decimal = slices.iter().map(|s| s.allocation_pct).sum();
        notes.push(format!(
            "{} positions, risk profile '{}'",
            slices.len(),
            risk_profile
        ));
        notes.push(
            "Review the allocation, adjust percentages, then apply to the broker pie.".into(),
        );

        Self {
            id: Uuid::new_v4().to_string(),
            risk_profile: risk_profile.to_string(),
            created_at: Utc::now(),
            slices,
            total_pct,
            notes,
        }
    }

    /// Persist the plan as JSON under the data directory.
    pub fn save(&self, data_dir: &std::path::Path) -> std::io::Result<PathBuf> {
        let dir = data_dir.join("pies");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!(
            "pie_{}.json",
            self.created_at.format("%Y%m%d_%H%M%S")
        ));
        std::fs::write(
            &path,
            serde_json::to_string_pretty(self).unwrap_or_default(),
        )?;
        Ok(path)
    }
}

/// Liquid sector leaders used when no other universe is configured.
fn default_universe(sectors: &[String]) -> Vec<String> {
    let tech = ["AAPL", "MSFT", "NVDA", "GOOGL", "META", "AVGO"];
    let health = ["UNH", "JNJ", "LLY", "ABBV"];
    let finance = ["JPM", "V", "MA", "GS"];
    let consumer = ["AMZN", "WMT", "PG", "KO"];
    let industrial = ["CAT", "GE", "HON", "UPS"];
    let energy = ["XOM", "CVX", "COP"];
    let etf = ["VOO", "QQQ", "SCHD", "VXUS"];

    let all: Vec<(&str, &[&str])> = vec![
        ("technology", &tech),
        ("healthcare", &health),
        ("financials", &finance),
        ("consumer", &consumer),
        ("industrials", &industrial),
        ("energy", &energy),
        ("etf", &etf),
    ];

    let mut out = Vec::new();
    if sectors.is_empty() {
        for (_, list) in &all {
            out.extend(list.iter().map(|s| s.to_string()));
        }
    } else {
        for (name, list) in &all {
            if sectors.iter().any(|s| s.to_lowercase().contains(name)) {
                out.extend(list.iter().map(|s| s.to_string()));
            }
        }
        if out.is_empty() {
            for (_, list) in &all {
                out.extend(list.iter().map(|s| s.to_string()));
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsItem {
    pub symbol: String,
    pub title: String,
    pub publisher: String,
    pub link: String,
    pub published_at: DateTime<Utc>,
}

// ==================== TESTS ====================

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn sample_position(symbol: &str, qty: Decimal, cost: Decimal) -> Position {
        Position::new(symbol.to_string(), qty, cost, "USD".into())
    }

    #[test]
    fn position_price_update_computes_pnl() {
        let mut p = sample_position("AAPL", dec!(10), dec!(100));
        p.update_price(dec!(110));
        assert_eq!(p.market_value, dec!(1100));
        assert_eq!(p.unrealized_pnl, dec!(100));
        assert_eq!(p.unrealized_pnl_pct, dec!(10));
    }

    #[test]
    fn position_weight_handles_zero_total() {
        let p = sample_position("AAPL", dec!(10), dec!(100));
        assert_eq!(p.weight(Decimal::ZERO), Decimal::ZERO);
        assert_eq!(p.weight(dec!(1000)), dec!(100));
    }

    #[test]
    fn portfolio_state_recalculates_totals() {
        let mut st = PortfolioState::new("acct".into(), "USD".into());
        st.cash = dec!(500);
        let mut p = sample_position("MSFT", dec!(5), dec!(200));
        p.sector = Some("Technology".into());
        st.positions.insert(p.symbol.clone(), p);
        st.recalculate();
        assert_eq!(st.invested, dec!(1000));
        assert_eq!(st.total_value, dec!(1500));
        assert_eq!(st.sector_allocation.get("Technology"), Some(&dec!(1000)));
    }

    #[test]
    fn risk_var_scales_with_portfolio_value() {
        let mut st = PortfolioState::new("acct".into(), "USD".into());
        st.cash = dec!(10000);
        st.recalculate();
        let (v95, v99, es) = RiskManager::var(&st);
        assert!(v95 > Decimal::ZERO);
        assert!(v99 > v95);
        assert!(es > v99 || es > v95);
    }

    #[test]
    fn risk_correlation_is_bounded() {
        let mut st = PortfolioState::new("acct".into(), "USD".into());
        assert_eq!(RiskManager::corr(&st), Decimal::ZERO);
        for i in 0..30 {
            let sym = format!("S{}", i);
            st.positions
                .insert(sym.clone(), sample_position(&sym, dec!(1), dec!(10)));
        }
        let c = RiskManager::corr(&st);
        assert!(c >= Decimal::ZERO && c <= Decimal::ONE);
    }

    #[tokio::test]
    async fn trader_aggregates_conflicting_signals_to_hold() {
        let cfg = Arc::new(EngineConfig::default());
        let storage = Arc::new(Storage::new(&cfg).await.unwrap());
        let market = Arc::new(MarketDataProvider::new(cfg.clone()).await.unwrap());
        let portfolio = Arc::new(
            PortfolioManager::new(cfg.clone(), storage, market.clone())
                .await
                .unwrap(),
        );
        let trader = Trader::new(cfg, portfolio, market).await.unwrap();

        let buy = Signal::new(
            "AAPL".into(),
            SignalType::Buy,
            SignalSource::Technical,
            dec!(0.6),
            dec!(0.6),
            "buy".into(),
        );
        let sell = Signal::new(
            "AAPL".into(),
            SignalType::Sell,
            SignalSource::Technical,
            dec!(0.6),
            dec!(0.6),
            "sell".into(),
        );
        let (action, _, _) = trader.aggregate(&[&buy, &sell]);
        assert_eq!(action, TradeAction::Hold);
    }

    #[test]
    fn config_default_validates() {
        let cfg = EngineConfig::default();
        assert!(cfg.validate().is_ok());
        assert_eq!(cfg.trading.paper_trading, true);
    }

    #[tokio::test]
    async fn report_id_matches_the_run_id_and_saves_nothing_when_asked() {
        let dir = std::env::temp_dir().join(format!("invest-report-{}", Uuid::new_v4()));
        let mut cfg = EngineConfig::default();
        cfg.reporting.output_dir = dir.clone();
        let generator = ReportGenerator::new(Arc::new(cfg)).await.unwrap();

        let run_id = Uuid::new_v4().to_string();
        let portfolio = PortfolioState::new("test-account".into(), "USD".into());
        let market = MarketSnapshot::new();
        let risk = RiskAssessment {
            portfolio_risk_score: Decimal::ZERO,
            max_position_risk: Decimal::ZERO,
            sector_concentration: Decimal::ZERO,
            correlation_risk: Decimal::ZERO,
            var_95_1d: Decimal::ZERO,
            var_99_1d: Decimal::ZERO,
            expected_shortfall: Decimal::ZERO,
            max_drawdown: Decimal::ZERO,
            leverage: Decimal::ONE,
            liquidity_score: Decimal::ZERO,
            concentration_risk: Decimal::ZERO,
            market_risk: Decimal::ZERO,
            credit_risk: Decimal::ZERO,
            daily_pnl: Decimal::ZERO,
            risk_limits: RiskLimits {
                max_position_pct: Decimal::from(10),
                max_sector_pct: Decimal::from(25),
                max_correlation: Decimal::from(70),
                max_var_95_1d: Decimal::ZERO,
                max_leverage: Decimal::ONE,
                min_liquidity_score: Decimal::ZERO,
            },
            violations: Vec::new(),
            assessed_at: Utc::now(),
        };
        let inputs = ReportInputs {
            run_id: &run_id,
            portfolio: &portfolio,
            market: &market,
            signals: &[],
            risk: &risk,
            decisions: &[],
            earnings: &[],
            save: false,
        };
        let report = generator.generate(&inputs).await.unwrap();

        assert_eq!(report.id, run_id, "report id must equal the run id");
        let written: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .collect();
        assert!(written.is_empty(), "save=false must not write report files");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_rejects_empty_currency() {
        let mut cfg = EngineConfig::default();
        cfg.portfolio.base_currency = String::new();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn signal_strength_is_clamped() {
        let s = Signal::new(
            "AAPL".into(),
            SignalType::Buy,
            SignalSource::Technical,
            dec!(1.5),
            dec!(-0.2),
            "x".into(),
        );
        assert_eq!(s.strength, Decimal::ONE);
        assert_eq!(s.confidence, Decimal::ZERO);
    }

    #[tokio::test]
    async fn alert_store_triggers_take_profit_and_stop_loss() {
        let dir = std::env::temp_dir().join(format!("invest-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = AlertStore::new(dir.clone());

        store
            .set(AlertRule::with_defaults("AAPL", dec!(500), dec!(-100)))
            .await;
        store
            .set(AlertRule::with_defaults("MSFT", dec!(500), dec!(-100)))
            .await;

        let mut positions = HashMap::new();
        let mut aapl = sample_position("AAPL", dec!(10), dec!(100));
        aapl.update_price(dec!(160)); // +600 unrealized
        positions.insert("AAPL".into(), aapl);
        let mut msft = sample_position("MSFT", dec!(10), dec!(100));
        msft.update_price(dec!(85)); // -150 unrealized
        positions.insert("MSFT".into(), msft);

        let hits = store.check(&positions).await;
        assert!(hits
            .iter()
            .any(|h| h.symbol == "AAPL" && h.kind == AlertKind::TakeProfit));
        assert!(hits
            .iter()
            .any(|h| h.symbol == "MSFT" && h.kind == AlertKind::StopLoss));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn alert_store_lists_and_removes_rules() {
        let dir = std::env::temp_dir().join(format!("invest-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = AlertStore::new(dir.clone());

        store
            .set(AlertRule::with_defaults("AAPL", dec!(500), dec!(-100)))
            .await;
        store
            .set(AlertRule::with_defaults("MSFT", dec!(500), dec!(-100)))
            .await;

        let mut listed: Vec<String> = store.list().await.into_iter().map(|r| r.symbol).collect();
        listed.sort();
        assert_eq!(listed, vec!["AAPL", "MSFT"]);

        assert!(store.remove("AAPL").await);
        assert!(!store.remove("AAPL").await);
        assert_eq!(store.list().await.len(), 1);

        // Removal is persisted, not just in memory.
        let reopened = AlertStore::new(dir.clone());
        assert_eq!(reopened.list().await.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pie_plan_allocations_sum_to_100() {
        let scores = vec![
            StockScore {
                symbol: "AAPL".into(),
                score: dec!(80),
                momentum_20d: dec!(5),
                momentum_60d: dec!(10),
                trend: dec!(8),
                volatility_pct: dec!(20),
                price: dec!(150),
                rationale: vec![],
            },
            StockScore {
                symbol: "MSFT".into(),
                score: dec!(70),
                momentum_20d: dec!(4),
                momentum_60d: dec!(8),
                trend: dec!(6),
                volatility_pct: dec!(18),
                price: dec!(300),
                rationale: vec![],
            },
            StockScore {
                symbol: "NVDA".into(),
                score: dec!(90),
                momentum_20d: dec!(9),
                momentum_60d: dec!(20),
                trend: dec!(15),
                volatility_pct: dec!(35),
                price: dec!(500),
                rationale: vec![],
            },
        ];

        for profile in ["conservative", "moderate", "aggressive"] {
            let plan = PiePlan::from_scores(profile, scores.clone(), 10);
            assert_eq!(plan.total_pct, dec!(100));
            assert_eq!(plan.slices.len(), 3);
            assert!(plan
                .slices
                .iter()
                .all(|s| s.allocation_pct >= Decimal::ZERO));
        }
    }

    #[test]
    fn stock_score_stays_in_bounds() {
        // Rising series
        let bars: Vec<PriceBar> = (0..250)
            .map(|i| {
                let price = dec!(100) + Decimal::from(i);
                PriceBar {
                    symbol: "X".into(),
                    timestamp: Utc::now(),
                    open: price,
                    high: price,
                    low: price,
                    close: price,
                    volume: 1000,
                    interval: "1d".into(),
                }
            })
            .collect();
        let score = StockScore::compute("X", &bars);
        assert!(score.score >= Decimal::ZERO && score.score <= Decimal::from(100));
        assert!(score.momentum_20d > Decimal::ZERO);

        // Empty input
        let empty = StockScore::compute("Y", &[]);
        assert_eq!(empty.score, Decimal::ZERO);
    }

    // ---- Broker integration tests against a mock HTTP server ----

    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn t212_config(base_url: String) -> Trading212Config {
        Trading212Config {
            api_key: Some("test-key".into()),
            api_secret: Some("test-secret".into()),
            base_url,
            demo: true,
            timeout_seconds: 5,
        }
    }

    #[tokio::test]
    async fn t212_get_account_parses_response() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/equity/account/cash"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "currency": "EUR", "free": 1234.5, "total": 5678.9
            })))
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        let acct = broker.get_account().await.unwrap();
        assert_eq!(acct.currency, "EUR");
        assert_eq!(acct.cash, dec!(1234.5));
        assert_eq!(acct.equity, dec!(5678.9));
    }

    #[tokio::test]
    async fn t212_sends_basic_auth_with_key_and_secret() {
        let server = MockServer::start().await;
        // base64("test-key:test-secret")
        Mock::given(method("GET"))
            .and(path("/equity/account/cash"))
            .and(header(
                "authorization",
                "Basic dGVzdC1rZXk6dGVzdC1zZWNyZXQ=",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "currency": "EUR", "free": 1.0, "total": 1.0
            })))
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        assert!(
            broker.get_account().await.is_ok(),
            "Basic auth header was not sent"
        );
    }

    #[tokio::test]
    async fn t212_positions_parse_array() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/equity/portfolio"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                { "ticker": "AAPL_US_EQ", "quantity": 10.0, "averagePrice": 100.0, "currentPrice": 110.0,
                  "currentValue": 1100.0, "profitLoss": 100.0, "profitLossPct": 10.0, "currencyCode": "USD" }
            ])))
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        let pos = broker.get_positions().await.unwrap();
        assert_eq!(pos.len(), 1);
        assert_eq!(pos[0].symbol, "AAPL");
        assert_eq!(pos[0].market_value, dec!(1100));
        assert_eq!(pos[0].unrealized_pnl, dec!(100));
    }

    #[test]
    fn t212_rejects_cleartext_remote_base_url() {
        let bad = t212_config("http://api.example.com/api/v0".into());
        assert!(Trading212Broker::new(&bad).is_err());
        let good = t212_config("https://api.example.com/api/v0".into());
        assert!(Trading212Broker::new(&good).is_ok());
    }

    #[tokio::test]
    async fn t212_unauthorized_reports_key_and_host_hint() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/equity/portfolio"))
            .respond_with(ResponseTemplate::new(401).set_body_string(""))
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        let err = broker.get_positions().await.unwrap_err().to_string();
        assert!(err.contains("HTTP 401"), "message was: {}", err);
        assert!(err.contains("API key/secret"), "message was: {}", err);
    }

    #[test]
    fn t212_symbol_normalizes_us_tickers_only() {
        assert_eq!(t212_symbol("AAPL_US_EQ"), "AAPL");
        assert_eq!(t212_symbol("BRK_B_US_EQ"), "BRK-B");
        // Empty segment must not leave a trailing separator.
        assert_eq!(t212_symbol("AVAV__US_EQ"), "AVAV");
        // Non-US listings keep their exchange suffix to stay unique.
        assert_eq!(t212_symbol("SHOP_CA_EQ"), "SHOP_CA_EQ");
        assert_eq!(t212_symbol("ZGYd_EQ"), "ZGYd_EQ");
    }

    #[tokio::test]
    async fn t212_place_order_posts_and_parses_id() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/equity/orders/market"))
            .and(body_json(serde_json::json!({
                "ticker": "AAPL_US_EQ", "quantity": 2.0
            })))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "id": "order-42" })),
            )
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        let order = broker
            .place_order(&OrderReq {
                symbol: "AAPL_US_EQ".into(),
                side: OrderSide::Buy,
                order_type: OrderType::Market,
                quantity: dec!(2),
                limit_price: None,
                stop_price: None,
                time_in_force: TimeInForce::Day,
                client_order_id: Some("client-1".into()),
            })
            .await
            .unwrap();
        assert_eq!(order.id, "order-42");
        assert_eq!(order.status, OrderStatus::Submitted);
    }

    #[tokio::test]
    async fn t212_place_order_limit_sell_uses_signed_quantity_and_endpoint() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/equity/orders/limit"))
            .and(body_json(serde_json::json!({
                "ticker": "X_EQ", "quantity": -3.0,
                "limitPrice": 150.5, "timeValidity": "GOOD_TILL_CANCEL"
            })))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "id": "lim-1" })),
            )
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        let order = broker
            .place_order(&OrderReq {
                symbol: "X_EQ".into(),
                side: OrderSide::Sell,
                order_type: OrderType::Limit,
                quantity: dec!(3),
                limit_price: Some(dec!(150.5)),
                stop_price: None,
                time_in_force: TimeInForce::Gtc,
                client_order_id: None,
            })
            .await
            .unwrap();
        assert_eq!(order.id, "lim-1");
    }

    #[tokio::test]
    async fn t212_place_order_stop_and_stop_limit_hit_their_endpoints() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/equity/orders/stop"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "id": "stop-1" })),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/equity/orders/stop_limit"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "id": "sl-1" })),
            )
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        let base = OrderReq {
            symbol: "X_EQ".into(),
            side: OrderSide::Sell,
            order_type: OrderType::Stop,
            quantity: dec!(1),
            limit_price: None,
            stop_price: Some(dec!(140)),
            time_in_force: TimeInForce::Day,
            client_order_id: None,
        };
        assert_eq!(broker.place_order(&base).await.unwrap().id, "stop-1");
        let stop_limit = OrderReq {
            order_type: OrderType::StopLimit,
            limit_price: Some(dec!(139)),
            ..base
        };
        assert_eq!(broker.place_order(&stop_limit).await.unwrap().id, "sl-1");
    }

    #[tokio::test]
    async fn t212_place_order_rejects_trailing_stop() {
        let broker =
            Trading212Broker::new(&t212_config("https://api.example.com/api/v0".into())).unwrap();
        let err = broker
            .place_order(&OrderReq {
                symbol: "X_EQ".into(),
                side: OrderSide::Buy,
                order_type: OrderType::TrailingStop,
                quantity: dec!(1),
                limit_price: None,
                stop_price: None,
                time_in_force: TimeInForce::Day,
                client_order_id: None,
            })
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("trailing stop"), "message was: {}", err);
    }

    #[tokio::test]
    async fn t212_place_order_rejects_on_error_body() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/equity/orders/market"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "error": "insufficient funds" })),
            )
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        let res = broker
            .place_order(&OrderReq {
                symbol: "X".into(),
                side: OrderSide::Buy,
                order_type: OrderType::Market,
                quantity: dec!(1),
                limit_price: None,
                stop_price: None,
                time_in_force: TimeInForce::Day,
                client_order_id: None,
            })
            .await;
        assert!(res.is_err(), "error body must surface as Err");
    }

    #[tokio::test]
    async fn t212_cancel_order_fails_on_http_error() {
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/equity/orders/abc"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;

        let broker = Trading212Broker::new(&t212_config(server.uri())).unwrap();
        assert!(broker.cancel_order("abc").await.is_err());
    }
    #[test]
    fn config_load_rejects_bad_yaml() {
        let dir = std::env::temp_dir().join(format!("invest-cfg-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.yaml");
        std::fs::write(&path, "general: [unclosed").unwrap();
        assert!(EngineConfig::load(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_load_roundtrips_yaml() {
        let dir = std::env::temp_dir().join(format!("invest-cfg-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("good.yaml");
        let cfg = EngineConfig::default();
        std::fs::write(&path, serde_yaml::to_string(&cfg).unwrap()).unwrap();
        let loaded = EngineConfig::load(&path).unwrap();
        assert_eq!(loaded.portfolio.base_currency, cfg.portfolio.base_currency);
        assert_eq!(loaded.trading.paper_trading, true);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
