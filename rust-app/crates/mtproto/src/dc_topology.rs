//! Built-in Telegram datacenter IP topology and cluster selection helpers.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};

use luxurygram_domain::{DcCluster, DcId};

use crate::config::{DcEndpoint, Environment, IpProtocolFamily, MTPROTO_PORT};

/// Built-in default IPv4 addresses matching `Telegram/SourceFiles/mtproto/mtproto_dc_options.cpp`.
pub const fn builtin_dc_ipv4(dc: u16, env: Environment) -> Option<Ipv4Addr> {
    match env {
        Environment::Test => match dc {
            1 => Some(Ipv4Addr::new(149, 154, 175, 10)),
            2 => Some(Ipv4Addr::new(149, 154, 167, 40)),
            3 => Some(Ipv4Addr::new(149, 154, 175, 117)),
            _ => None,
        },
        Environment::Prod => match dc {
            1 => Some(Ipv4Addr::new(149, 154, 175, 50)),
            2 => Some(Ipv4Addr::new(149, 154, 167, 51)),
            3 => Some(Ipv4Addr::new(149, 154, 175, 100)),
            4 => Some(Ipv4Addr::new(149, 154, 167, 91)),
            5 => Some(Ipv4Addr::new(149, 154, 171, 5)),
            203 => Some(Ipv4Addr::new(91, 105, 192, 100)),
            _ => None,
        },
    }
}

/// Built-in default IPv6 addresses matching `Telegram/SourceFiles/mtproto/mtproto_dc_options.cpp`.
pub const fn builtin_dc_ipv6(dc: u16, env: Environment) -> Option<Ipv6Addr> {
    match env {
        Environment::Test => match dc {
            1 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf001, 0, 0, 0, 0x000e,
            )),
            2 => Some(Ipv6Addr::new(
                0x2001, 0x067c, 0x04e8, 0xf002, 0, 0, 0, 0x000e,
            )),
            3 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf003, 0, 0, 0, 0x000e,
            )),
            _ => None,
        },
        Environment::Prod => match dc {
            1 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf001, 0, 0, 0, 0x000a,
            )),
            2 => Some(Ipv6Addr::new(
                0x2001, 0x067c, 0x04e8, 0xf002, 0, 0, 0, 0x000a,
            )),
            3 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23d, 0xf003, 0, 0, 0, 0x000a,
            )),
            4 => Some(Ipv6Addr::new(
                0x2001, 0x067c, 0x04e8, 0xf004, 0, 0, 0, 0x000a,
            )),
            5 => Some(Ipv6Addr::new(
                0x2001, 0x0b28, 0xf23f, 0xf005, 0, 0, 0, 0x000a,
            )),
            _ => None,
        },
    }
}

/// Returns whether `(dc, env)` is part of Telegram's built-in topology.
pub const fn is_supported_dc(dc: u16, env: Environment) -> bool {
    match env {
        Environment::Test => matches!(dc, 1..=3),
        Environment::Prod => matches!(dc, 1..=5 | 203),
    }
}

/// Enumerates all built-in DC endpoints for `env` and `cluster`.
pub fn builtin_dc_endpoints(env: Environment, cluster: DcCluster) -> Vec<DcEndpoint> {
    let ids: &[u16] = match env {
        Environment::Prod => &[1, 2, 3, 4, 5, 203],
        Environment::Test => &[1, 2, 3],
    };

    ids.iter()
        .filter_map(|&raw_dc| {
            let dc = DcId::try_new(raw_dc).ok()?;
            Some(DcEndpoint {
                dc,
                cluster,
                environment: env,
                ipv4: builtin_dc_ipv4(raw_dc, env).map(|ip| SocketAddrV4::new(ip, MTPROTO_PORT)),
                ipv6: builtin_dc_ipv6(raw_dc, env)
                    .map(|ip| SocketAddrV6::new(ip, MTPROTO_PORT, 0, 0)),
            })
        })
        .collect()
}

/// Selects preferred socket IP according to [`IpProtocolFamily`].
pub fn select_dc_ip(dc: DcId, env: Environment, family: IpProtocolFamily) -> Option<IpAddr> {
    match family {
        IpProtocolFamily::PreferIpv6 => builtin_dc_ipv6(dc.get(), env)
            .map(IpAddr::V6)
            .or_else(|| builtin_dc_ipv4(dc.get(), env).map(IpAddr::V4)),
        IpProtocolFamily::Ipv4Only => builtin_dc_ipv4(dc.get(), env).map(IpAddr::V4),
    }
}
