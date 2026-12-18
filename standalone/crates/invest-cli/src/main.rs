//! Invest CLI - Command line interface for the investment engine

use anyhow::Result;
use clap::{Parser, Subcommand};
use invest_core::{EngineConfig, InvestEngine};
use std::path::PathBuf;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[derive(Parser)]
#[command(name = "invest")]
#[command(about = "Investment analysis engine", long_about = None)]
#[command(version)]
struct Cli {
    /// Configuration file path
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    /// Data directory
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    /// Log level
    #[arg(long, global = true, default_value = "info")]
    log_level: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a full analysis cycle
    Analyze {
        #[arg(short, long, default_value = "markdown")]
        format: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Quick health check
    Health,
    /// Show portfolio summary
    Portfolio {
        #[arg(short, long)]
        detail: bool,
    },
    /// Show market overview
    Market,
    /// Generate signals for portfolio
    Signals {
        #[arg(short, long)]
        symbol: Option<String>,
    },
    /// Show risk assessment
    Risk,
    /// Show upcoming earnings
    Earnings {
        #[arg(short, long, default_value = "7")]
        days: u32,
    },
    /// Evaluate a trade (paper trading)
    Trade {
        symbol: String,
        action: String,
        quantity: rust_decimal::Decimal,
        #[arg(short, long)]
        limit: Option<rust_decimal::Decimal>,
    },
    /// Show configuration
    Config {
        #[arg(long)]
        effective: bool,
    },
    /// Show recent reports
    Reports {
        #[arg(short, long, default_value = "10")]
        limit: usize,
    },
    /// Build a pie allocation (interactive review flow in the plugin UI)
    Pie {
        /// Risk profile: conservative, moderate, aggressive
        #[arg(short, long, default_value = "moderate")]
        risk: String,
        /// Maximum number of positions
        #[arg(short, long, default_value = "10")]
        max_stocks: usize,
        /// Preferred sectors (comma separated)
        #[arg(short, long, value_delimiter = ',')]
        sectors: Vec<String>,
        /// Symbols to exclude (comma separated)
        #[arg(short, long, value_delimiter = ',')]
        exclude: Vec<String>,
        /// Save the plan as JSON in the data directory
        #[arg(long)]
        save: bool,
    },
    /// Manage boundary alerts (take profit / stop loss / trailing stop)
    Alerts {
        /// Action: list, set, check, remove
        #[arg(default_value = "check")]
        action: String,
        /// Symbol (required for set/remove)
        symbol: Option<String>,
        /// Take profit in account currency (default 500)
        #[arg(long)]
        tp: Option<rust_decimal::Decimal>,
        /// Stop loss in account currency (default -100)
        #[arg(long, allow_hyphen_values = true)]
        sl: Option<rust_decimal::Decimal>,
        /// Trailing stop percentage
        #[arg(long)]
        trailing: Option<rust_decimal::Decimal>,
    },
    /// Recent news for portfolio or given symbols
    News {
        /// Lookback window in hours
        #[arg(short, long, default_value = "28")]
        hours: u32,
        /// Symbols (default: portfolio holdings)
        #[arg(short, long, value_delimiter = ',')]
        symbols: Vec<String>,
    },
    /// Create config, directories and API keys in the user profile (outside the project)
    Init {
        /// Broker ids to prepare (trading212, alpaca, ibkr)
        #[arg(long, value_delimiter = ',')]
        brokers: Vec<String>,
        /// Overwrite an existing configuration
        #[arg(long)]
        force: bool,
    },
    /// Run analysis repeatedly on a schedule (Ctrl-C to stop)
    Daemon {
        /// Minutes between runs
        #[arg(long, default_value = "360")]
        interval_minutes: u64,
        /// Stop after N runs (default: run forever)
        #[arg(long)]
        max_runs: Option<u32>,
        /// Run exactly once (equivalent to --max-runs 1)
        #[arg(long)]
        once: bool,
        /// Check boundary alerts after each run
        #[arg(long, default_value = "true")]
        check_alerts: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    let log_level = cli.log_level.parse().unwrap_or(tracing::Level::INFO);
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(format!(
            "invest={},invest_core={}",
            log_level, log_level
        )))
        .with(tracing_subscriber::fmt::layer().with_target(false))
        .init();

    let mut config = if let Some(path) = cli.config.clone() {
        EngineConfig::load(&path)?
    } else {
        EngineConfig::load_or_default("./config.yaml")?
    };

    if let Some(data_dir) = cli.data_dir {
        config.general.data_dir = data_dir;
    }

    // init runs before the engine exists and writes outside the project.
    if let Commands::Init { brokers, force } = &cli.command {
        run_init(brokers, *force)?;
        return Ok(());
    }

    config.validate()?;

    let engine = InvestEngine::new(config).await?;

    match cli.command {
        Commands::Analyze { format, output } => {
            info!("Running analysis cycle...");
            let result = engine.run_analysis().await?;

            let output_str = match format.as_str() {
                "json" => serde_json::to_string_pretty(&result)?,
                "markdown" | "md" => format_report_markdown(&result.report),
                _ => return Err(anyhow::anyhow!("Unknown format: {}", format)),
            };

            if let Some(path) = output {
                tokio::fs::write(&path, &output_str).await?;
                info!("Report saved to {}", path.display());
            } else {
                println!("{}", output_str);
            }
        }

        Commands::Health => {
            info!("Running health check...");
            let health = engine.health_check().await?;
            println!("Portfolio Value: ${:.2}", health.portfolio_value);
            println!("Positions: {}", health.positions_count);
            println!(
                "Last Update: {}",
                health.last_update.format("%Y-%m-%d %H:%M:%S UTC")
            );
            println!("Market Data Fresh: {}", health.market_data_fresh);
            println!(
                "Connectivity: {}",
                if health.connectivity_ok {
                    "OK"
                } else {
                    "FAILED"
                }
            );
        }

        Commands::Portfolio { detail } => {
            let portfolio = engine.portfolio.refresh().await?;
            println!("Total Value: ${:.2}", portfolio.total_value);
            println!("Cash: ${:.2}", portfolio.cash);
            println!("Invested: ${:.2}", portfolio.invested);
            println!("Unrealized P&L: ${:+.2}", portfolio.unrealized_pnl);
            println!(
                "Day Change: ${:+.2} ({:+.2}%)",
                portfolio.day_change, portfolio.day_change_pct
            );
            println!("Positions: {}", portfolio.positions.len());

            if detail {
                println!("\nPositions:");
                for (symbol, pos) in &portfolio.positions {
                    println!(
                        "  {}: {} shares @ ${:.2} = ${:.2} ({:+.2}%)",
                        symbol,
                        pos.quantity,
                        pos.current_price,
                        pos.market_value,
                        pos.unrealized_pnl_pct
                    );
                }
            }
        }

        Commands::Market => {
            let portfolio = engine.portfolio.refresh().await?;
            let market = engine.market_data.fetch_snapshot(&portfolio).await?;

            println!(
                "Market Snapshot ({}):",
                market.timestamp.format("%Y-%m-%d %H:%M:%S UTC")
            );
            if let Some(spy) = market.indices.get("SPY") {
                println!("  SPY: {:+.2}%", spy.change_pct);
            }
            if let Some(qqq) = market.indices.get("QQQ") {
                println!("  QQQ: {:+.2}%", qqq.change_pct);
            }
            if let Some(vix) = market.vix {
                println!("  VIX: {:.2}", vix);
            }
            println!(
                "  Breadth: {} advancing / {} declining",
                market.market_breadth.advancing, market.market_breadth.declining
            );
        }

        Commands::Signals { symbol } => {
            let portfolio = engine.portfolio.refresh().await?;
            let market = engine.market_data.fetch_snapshot(&portfolio).await?;
            let signals = engine.signal_engine.generate(&portfolio, &market).await?;

            let filtered: Vec<_> = if let Some(sym) = symbol {
                signals.into_iter().filter(|s| s.symbol == sym).collect()
            } else {
                signals
            };

            if filtered.is_empty() {
                println!("No signals generated.");
            } else {
                for signal in filtered {
                    println!(
                        "{} | {:?} | {:?} | Strength: {:.0}% | Confidence: {:.0}% | {}",
                        signal.symbol,
                        signal.signal_type,
                        signal.source,
                        signal.strength * rust_decimal::Decimal::from(100),
                        signal.confidence * rust_decimal::Decimal::from(100),
                        signal.rationale
                    );
                }
            }
        }

        Commands::Risk => {
            let portfolio = engine.portfolio.refresh().await?;
            let market = engine.market_data.fetch_snapshot(&portfolio).await?;
            let signals = engine.signal_engine.generate(&portfolio, &market).await?;
            let risk = engine.risk_manager.assess(&portfolio, &signals).await?;

            println!("Portfolio Risk Score: {:.1}/100", risk.portfolio_risk_score);
            println!("Max Position Risk: {:.1}%", risk.max_position_risk);
            println!("Sector Concentration: {:.1}%", risk.sector_concentration);
            println!("Correlation Risk: {:.1}%", risk.correlation_risk);
            println!("VaR 95% 1d: ${:.2}", risk.var_95_1d);
            println!("Leverage: {:.2}x", risk.leverage);
            println!("Liquidity Score: {:.1}/100", risk.liquidity_score);

            if !risk.violations.is_empty() {
                println!("\nViolations:");
                for v in &risk.violations {
                    println!(
                        "  [{:?}] {}: {:.1} > {:.1}",
                        v.severity, v.rule, v.current_value, v.limit
                    );
                }
            }
        }

        Commands::Earnings { days } => {
            let portfolio = engine.portfolio.refresh().await?;
            let earnings = engine
                .earnings_tracker
                .check_upcoming(&portfolio, days)
                .await?;

            if earnings.is_empty() {
                println!("No upcoming earnings in {} days.", days);
            } else {
                println!("Upcoming Earnings ({} days):", days);
                for e in earnings {
                    println!(
                        "  {} ({}) - {} | Est: {:?} | Prev: {:?}",
                        e.symbol,
                        e.name,
                        e.date.format("%Y-%m-%d"),
                        e.estimate,
                        e.previous
                    );
                }
            }
        }

        Commands::Trade {
            symbol,
            action,
            quantity,
            limit: _,
        } => {
            let portfolio = engine.portfolio.refresh().await?;
            let market = engine.market_data.fetch_snapshot(&portfolio).await?;
            let signals = engine.signal_engine.generate(&portfolio, &market).await?;
            let risk = engine.risk_manager.assess(&portfolio, &signals).await?;
            let decisions = engine.trader.generate_decisions(&signals, &risk).await?;

            let decision = decisions.iter().find(|d| {
                d.symbol == symbol
                    && format!("{:?}", d.action).to_lowercase() == action.to_lowercase()
            });

            if let Some(d) = decision {
                println!(
                    "Found decision: {} {} shares @ ${:.2}",
                    d.action, d.quantity, d.estimated_price
                );
                println!("Rationale: {}", d.rationale);

                let check = engine
                    .risk_manager
                    .check_pre_trade(
                        &symbol,
                        d.action,
                        quantity.max(d.quantity),
                        d.estimated_price,
                    )
                    .await?;
                if check.passed {
                    println!("Pre-trade check: PASSED");
                    if engine.config().trading.paper_trading {
                        println!(
                            "Paper trade (simulated): {} {} @ ${:.2}",
                            d.action, quantity, d.estimated_price
                        );
                    } else {
                        println!("LIVE TRADING NOT ENABLED - Set paper_trading=false in config");
                    }
                } else {
                    println!("Pre-trade check: FAILED");
                    for w in check.warnings {
                        println!("  Warning: {}", w);
                    }
                }
            } else {
                println!("No matching decision found for {} {}", action, symbol);
            }
        }

        Commands::Config { effective } => {
            let config = engine.config();
            if effective {
                println!("{}", serde_yaml::to_string(config)?);
            } else {
                println!("Config loaded from: {:?}", cli.config);
                println!("Data dir: {}", config.general.data_dir.display());
            }
        }

        Commands::Reports { limit } => {
            let reports = engine.storage.get_recent_runs(limit).await?;
            if reports.is_empty() {
                println!("No reports found.");
            }
            for run in reports {
                println!(
                    "{} | {} | {}",
                    run.id,
                    run.started_at.format("%Y-%m-%d %H:%M"),
                    run.completed_at.format("%H:%M:%S")
                );
            }
        }

        Commands::Pie {
            risk,
            max_stocks,
            sectors,
            exclude,
            save,
        } => {
            println!(
                "Scanning market for {} stocks (risk: {})...",
                max_stocks, risk
            );
            let plan = engine
                .build_pie(&risk, max_stocks, &sectors, &[], &exclude)
                .await?;

            println!(
                "\nProposed allocation ({} positions, total {:.1}%):",
                plan.slices.len(),
                plan.total_pct
            );
            println!(
                "{:<8} {:>8} {:>10} {:>12}",
                "Symbol", "Score", "Price", "Allocation"
            );
            for s in &plan.slices {
                println!(
                    "{:<8} {:>8.1} {:>10.2} {:>11.1}%",
                    s.symbol, s.score, s.price, s.allocation_pct
                );
            }
            for n in &plan.notes {
                println!("\n  {}", n);
            }
            if save {
                let path = plan.save(&engine.config().general.data_dir)?;
                println!("\nSaved: {}", path.display());
            }
        }

        Commands::Alerts {
            action,
            symbol,
            tp,
            sl,
            trailing,
        } => {
            let store = invest_core::AlertStore::new(engine.config().general.data_dir.clone());
            match action.as_str() {
                "list" => {
                    let rules = store.list().await;
                    if rules.is_empty() {
                        println!("No alert rules. Use: invest alerts set AAPL --tp 500 --sl -100");
                    }
                    for r in rules {
                        println!(
                            "{} | TP: {:?} | SL: {:?} | Trailing: {:?}% | enabled: {}",
                            r.symbol, r.take_profit, r.stop_loss, r.trailing_stop_pct, r.enabled
                        );
                    }
                }
                "set" => {
                    let sym = symbol.ok_or_else(|| anyhow::anyhow!("Symbol required"))?;
                    let tp = tp.unwrap_or(rust_decimal::Decimal::from(500));
                    let sl = sl.unwrap_or(rust_decimal::Decimal::from(-100));
                    let mut rule = invest_core::AlertRule::with_defaults(&sym, tp, sl);
                    rule.trailing_stop_pct = trailing;
                    store.set(rule).await;
                    println!(
                        "Alert set for {}: take profit ${:.2}, stop loss ${:.2}{}",
                        sym,
                        tp,
                        sl,
                        trailing
                            .map(|t| format!(", trailing {:.1}%", t))
                            .unwrap_or_default()
                    );
                }
                "remove" => {
                    let sym = symbol.ok_or_else(|| anyhow::anyhow!("Symbol required"))?;
                    println!("Removed: {}", store.remove(&sym).await);
                }
                _ => {
                    // check
                    let portfolio = engine.portfolio.refresh().await?;
                    let hits = store.check(&portfolio.positions).await;
                    if hits.is_empty() {
                        println!("No alerts triggered.");
                    }
                    for h in hits {
                        println!("[{:?}] {}", h.kind, h.message);
                    }
                }
            }
        }

        Commands::News { hours, symbols } => {
            let syms = if symbols.is_empty() {
                let p = engine.portfolio.refresh().await?;
                p.positions.keys().cloned().collect::<Vec<_>>()
            } else {
                symbols
            };
            if syms.is_empty() {
                println!("No symbols: pass --symbols or add positions first.");
            } else {
                let items = engine.get_news(&syms, hours).await?;
                if items.is_empty() {
                    println!("No news in the last {} hours.", hours);
                }
                for it in items {
                    println!(
                        "[{}] {} - {} ({} )",
                        it.symbol,
                        it.published_at.format("%m-%d %H:%M"),
                        it.title,
                        it.publisher
                    );
                    if !it.link.is_empty() {
                        println!("    {}", it.link);
                    }
                }
            }
        }

        Commands::Daemon {
            interval_minutes,
            max_runs,
            once,
            check_alerts,
        } => {
            let max = if once { Some(1) } else { max_runs };
            let store = engine.alert_store();
            let mut count: u32 = 0;

            loop {
                info!("Daemon run {}", count + 1);
                match engine.run_analysis().await {
                    Ok(result) => {
                        println!(
                            "Run {} complete: portfolio ${:.2} | signals {} | decisions {}",
                            result.run_id,
                            result.report.portfolio_summary.total_value,
                            result.signals.len(),
                            result.decisions.len()
                        );
                        if check_alerts {
                            let portfolio = engine.portfolio.refresh().await?;
                            for hit in store.check(&portfolio.positions).await {
                                println!("  [ALERT][{:?}] {}", hit.kind, hit.message);
                            }
                        }
                    }
                    Err(e) => println!("Run failed: {}", e),
                }

                count += 1;
                if let Some(m) = max {
                    if count >= m {
                        break;
                    }
                }

                println!(
                    "Next run in {} minutes (Ctrl-C to stop)...",
                    interval_minutes
                );
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(interval_minutes * 60)) => {}
                    _ = tokio::signal::ctrl_c() => {
                        println!("Daemon stopped.");
                        break;
                    }
                }
            }
        }

        Commands::Init { .. } => unreachable!("init handled before engine creation"),
    }

    Ok(())
}

fn run_init(brokers: &[String], force: bool) -> Result<()> {
    use std::io::Write;

    let config_dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("invest-connector");
    let data_dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("invest-connector");

    std::fs::create_dir_all(&config_dir)?;
    std::fs::create_dir_all(data_dir.join("reports"))?;
    std::fs::create_dir_all(data_dir.join("backup"))?;
    std::fs::create_dir_all(data_dir.join("cache"))?;

    println!("Config dir: {}", config_dir.display());
    println!("Data dir:   {}", data_dir.display());

    // Write config.yaml outside the project directory.
    let config_file = config_dir.join("config.yaml");
    if config_file.exists() && !force {
        println!(
            "Config already exists (use --force to overwrite): {}",
            config_file.display()
        );
    } else {
        let cfg = EngineConfig::default();
        let yaml = serde_yaml::to_string(&cfg)?;
        std::fs::write(&config_file, yaml)?;
        println!("Wrote {}", config_file.display());
    }

    // Generate internal API keys next to the config, in the user profile.
    let keys_file = config_dir.join("internal_keys.json");
    if keys_file.exists() && !force {
        println!(
            "Keys already exist (use --force to rotate): {}",
            keys_file.display()
        );
    } else {
        let key = |len: usize| -> String {
            use std::fmt::Write as _;
            let mut s = String::new();
            while s.len() < len {
                let _ = write!(s, "{}", uuid::Uuid::new_v4().simple());
            }
            s.truncate(len);
            s
        };
        let keys = serde_json::json!({
            "engine_api_key": key(64),
            "mcp_api_key": key(64),
            "webhook_secret": key(64),
            "created_at": chrono::Utc::now().to_rfc3339(),
        });
        let mut f = std::fs::File::create(&keys_file)?;
        f.write_all(serde_json::to_string_pretty(&keys)?.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&keys_file)?.permissions();
            perms.set_mode(0o600);
            std::fs::set_permissions(&keys_file, perms)?;
        }
        println!("Wrote {}", keys_file.display());
    }

    for broker in brokers {
        println!("Broker '{}': set its API key in the config or via the Cindy settings UI (stored in the OS keyring).", broker);
    }

    println!("\nNext steps:");
    println!("  1. invest --config \"{}\" health", config_file.display());
    println!("  2. invest --config \"{}\" analyze", config_file.display());
    println!(
        "  3. invest-mcp --config \"{}\"   (for MCP clients)",
        config_file.display()
    );

    Ok(())
}

fn format_report_markdown(report: &invest_core::Report) -> String {
    let mut md = String::new();

    md.push_str(&format!(
        "# Investment Report - {}\n\n",
        report.generated_at.format("%Y-%m-%d %H:%M UTC")
    ));
    md.push_str(&format!("**Run ID:** {}\n\n", report.id));

    let ps = &report.portfolio_summary;
    md.push_str("## Portfolio Summary\n\n");
    md.push_str(&format!("- **Total Value:** ${:.2}\n", ps.total_value));
    md.push_str(&format!("- **Cash:** ${:.2}\n", ps.cash));
    md.push_str(&format!("- **Invested:** ${:.2}\n", ps.invested));
    md.push_str(&format!(
        "- **Unrealized P&L:** ${:.2}\n",
        ps.unrealized_pnl
    ));
    md.push_str(&format!(
        "- **Day Change:** ${:+.2} ({:+.2}%)\n",
        ps.day_change, ps.day_change_pct
    ));
    md.push_str(&format!("- **Positions:** {}\n\n", ps.positions_count));

    md.push_str("### Top Holdings\n\n");
    md.push_str("| Symbol | Value | Weight | P&L | P&L % |\n");
    md.push_str("|--------|-------|--------|-----|-------|\n");
    for h in &ps.top_holdings {
        md.push_str(&format!(
            "| {} | ${:.2} | {:.1}% | ${:+.2} | {:+.2}% |\n",
            h.symbol, h.market_value, h.weight_pct, h.unrealized_pnl, h.unrealized_pnl_pct
        ));
    }
    md.push('\n');

    md.push_str("## Signals\n\n");
    if report.signals.is_empty() {
        md.push_str("No signals generated.\n\n");
    } else {
        md.push_str("| Symbol | Type | Source | Strength | Confidence | Rationale |\n");
        md.push_str("|--------|------|--------|----------|------------|-----------|\n");
        for s in &report.signals {
            md.push_str(&format!(
                "| {} | {} | {} | {:.0}% | {:.0}% | {} |\n",
                s.symbol,
                s.signal_type,
                s.source,
                s.strength * rust_decimal::Decimal::from(100),
                s.confidence * rust_decimal::Decimal::from(100),
                s.rationale
            ));
        }
    }
    md.push('\n');

    md
}
