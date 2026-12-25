//! The declaration macro behind every [`Spec`](crate::Spec) in
//! [`ops`](crate::ops).

/// Builds one operation's [`Spec`](crate::Spec).
///
/// `cli` names the command group and leaf, plus an optional top-level
/// shortcut that shares the operation's `about`. An operation is either an
/// MCP tool, `mcp: (tool name, description)` titled with `title` unless it
/// names its own, or `cli_only` with the reason.
macro_rules! spec {
    (
        name: $name:literal,
        title: $title:literal,
        about: $about:literal,
        $(long_about: $long_about:literal,)?
        policy: $policy:ident,
        view: $view:expr,
        cli: ($group:literal, $leaf:literal $(, shortcut: $shortcut:literal)?),
        mcp: ($tool:literal, $description:literal $(, title: $mcp_title:literal)? $(,)?) $(,)?
    ) => {
        $crate::Spec {
            name: $name,
            title: $title,
            about: $about,
            long_about: $crate::macros::spec!(@option $($long_about)?),
            policy: $crate::Policy::$policy,
            adapters: $crate::Adapters::Both {
                #[cfg(feature = "cli")]
                cli: $crate::macros::spec!(@cli $about, $group, $leaf $(, $shortcut)?),
                #[cfg(feature = "mcp")]
                mcp: $crate::McpFace {
                    name: $tool,
                    title: $crate::macros::spec!(@first $($mcp_title,)? $title),
                    description: $description,
                },
            },
            view: $view,
        }
    };
    (
        name: $name:literal,
        title: $title:literal,
        about: $about:literal,
        $(long_about: $long_about:literal,)?
        policy: $policy:ident,
        view: $view:expr,
        cli: ($group:literal, $leaf:literal),
        cli_only: $reason:literal $(,)?
    ) => {
        $crate::Spec {
            name: $name,
            title: $title,
            about: $about,
            long_about: $crate::macros::spec!(@option $($long_about)?),
            policy: $crate::Policy::$policy,
            adapters: $crate::Adapters::CliOnly {
                #[cfg(feature = "cli")]
                cli: $crate::macros::spec!(@cli $about, $group, $leaf),
                reason: $reason,
            },
            view: $view,
        }
    };
    (@cli $about:literal, $group:literal, $leaf:literal $(, $shortcut:literal)?) => {
        $crate::CliFace {
            group: $group,
            name: $leaf,
            shortcut: $crate::macros::spec!(@shortcut $about $(, $shortcut)?),
        }
    };
    (@first $first:literal $(, $rest:literal)*) => {
        $first
    };
    (@option) => {
        None
    };
    (@option $value:literal) => {
        Some($value)
    };
    (@shortcut $about:literal) => {
        None
    };
    (@shortcut $about:literal, $shortcut:literal) => {
        Some($crate::Shortcut {
            name: $shortcut,
            about: $about,
        })
    };
}

pub(crate) use spec;

/// Makes each listed operation an MCP tool.
///
/// A plain operation takes its parameters as arguments and returns its
/// output as is; a write says after `=>` how to check whether it took effect,
/// its [`RETRY_CHECK`](crate::mcp::McpOperation::RETRY_CHECK). After `lists:`,
/// an operation takes only `verbose` and returns its output list wrapped in
/// [`Items`](crate::mcp::Items); after `gets:`, an operation takes the named
/// [`Verbose`](crate::mcp::Verbose) arguments. Both return each model as its
/// [`Compact`](crate::mcp::Compact) view unless `verbose` is set.
macro_rules! mcp_tools {
    (
        $($operation:ty $(=> $check:literal)?),* $(,)?
        $(; lists: $($list:ty),* $(,)?)?
        $(; gets: $($get:ty => $args:ty),* $(,)?)?
    ) => {
        $(
            #[cfg(feature = "mcp")]
            impl $crate::mcp::McpOperation for $operation {
                type Args = <$operation as $crate::Operation>::Params;
                type Shape = ();
                type Result = <$operation as $crate::Operation>::Output;
                $(const RETRY_CHECK: Option<&'static str> = Some($check);)?

                fn params(args: Self::Args) -> (Self::Params, ()) {
                    $crate::mcp::unshaped(args)
                }

                fn result(output: Self::Output, (): ()) -> profilarr_core::Result<Self::Result> {
                    Ok(output)
                }
            }
        )*
        $($(
            #[cfg(feature = "mcp")]
            impl $crate::mcp::McpOperation for $list {
                type Args = $crate::mcp::VerboseArgs;
                type Shape = bool;
                type Result = $crate::mcp::Items<$crate::mcp::Shaped<
                    <<<$list as $crate::Operation>::Output as IntoIterator>::Item as $crate::mcp::Compact>::View,
                    <<$list as $crate::Operation>::Output as IntoIterator>::Item,
                >>;

                fn params(args: Self::Args) -> (Self::Params, bool) {
                    $crate::mcp::Verbose::split(args)
                }

                fn result(output: Self::Output, verbose: bool) -> profilarr_core::Result<Self::Result> {
                    Ok(output
                        .into_iter()
                        .map(|item| $crate::mcp::Shaped::new(item, verbose))
                        .collect::<Vec<_>>()
                        .into())
                }
            }
        )*)?
        $($(
            #[cfg(feature = "mcp")]
            impl $crate::mcp::McpOperation for $get {
                type Args = $args;
                type Shape = bool;
                type Result = $crate::mcp::Shaped<
                    <<$get as $crate::Operation>::Output as $crate::mcp::Compact>::View,
                    <$get as $crate::Operation>::Output,
                >;

                fn params(args: Self::Args) -> (Self::Params, bool) {
                    $crate::mcp::Verbose::split(args)
                }

                fn result(output: Self::Output, verbose: bool) -> profilarr_core::Result<Self::Result> {
                    Ok($crate::mcp::Shaped::new(output, verbose))
                }
            }
        )*)?
    };
}

pub(crate) use mcp_tools;

/// Makes each listed operation a CLI command whose arguments are its
/// parameters and whose output is shown as it is.
macro_rules! cli_shows {
    ($($operation:ty),* $(,)?) => {$(
        #[cfg(feature = "cli")]
        impl $crate::cli::CliOperation for $operation {
            type Args = <$operation as $crate::Operation>::Params;

            fn params(args: &Self::Args) -> Self::Params {
                args.clone()
            }
        }
    )*};
}

pub(crate) use cli_shows;
