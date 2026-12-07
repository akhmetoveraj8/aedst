---
title: Code quality tooling
description: Android Lint, detekt with compose-rules, ktlint, Konsist and StrictMode, how they are wired and why each rule is tuned.
---

# Android code quality tooling

> **UNVERIFIED.** Android is frozen and has not been built with this configuration: the authoring machine has JDK 21
> but no Android SDK, and Gradle was not run (it would download artifacts). Every version below was checked against
> its registry on 2026-12-07; none was compiled or executed. Expect the first run to need fixes and baselines.

One tool per concern, all wired once in the build-logic convention plugins
(`apps/android/build-logic/convention`), never per module.

| Concern | Tool | Version | Where it is configured |
|---|---|---|---|
| Formatting and style | ktlint (via `org.jlleitschuh.gradle.ktlint`) | engine 1.8.0, plugin 14.2.0 | `.editorconfig`, `DetektConventionPlugin.kt` (engine pin) |
| Semantic static analysis | detekt (`dev.detekt`) | 2.0.0-alpha.7 (owner-approved pre-release) | `detekt.yml`, `DetektConventionPlugin.kt` |
| Compose rules (detekt) | `io.nlopez.compose.rules:detekt` | 0.6.10 (built against detekt 2.0.0-alpha.7) | `Compose:` block of `detekt.yml` |
| Android and Compose platform checks | Android Lint (AGP) + the lint checks bundled in the AndroidX Compose artifacts | AGP 9.6.0-alpha08 | `LintConvention.kt`, `lint.xml` |
| Architecture rules | Konsist (`com.lemonappdev:konsist`) | 1.0.0-beta.1 | `apps/android/konsist` |
| Runtime misuse (disk/network on main thread, leaks) | StrictMode | platform API | `core/common` `DebugStrictMode.kt` |

Version sources (Maven Central / Gradle Plugin Portal `maven-metadata.xml`, read 2026-12-07):
`dev/detekt/detekt-gradle-plugin` (latest 2.0.0-alpha.7), `io/nlopez/compose/rules/detekt` (0.6.10),
`com/pinterest/ktlint/ktlint-cli` (1.8.0), `org/jlleitschuh/gradle/ktlint-gradle` (14.2.0, plugin portal),
`com/lemonappdev/konsist` (1.0.0-beta.1; latest stable 0.18.1). Konsist is a pre-release under the owner decision of
2026-11-25 (latest published release, pre-releases included).

## Running it

`task android:lint` runs `ktlintCheck detekt lintDebug :konsist:test`; `make check` in `apps/android` adds the JVM
unit tests. CI (`android-ci.yml`, `lint` job) runs the same tasks as separate steps. Format with `make format`
(`ktlintFormat`); the post-edit hook runs `ktlint -F` on each edited file.

## ktlint, not ktfmt

ktlint is kept. It is both a formatter and a linter with per-rule configuration in `.editorconfig` (the Compose
naming exemption `ktlint_function_naming_ignore_when_annotated_with = Composable`, `no-wildcard-imports`, per-path
`filename` exemptions), it is already wired in Gradle and in the post-edit hook, and the codebase is formatted to it.
ktfmt is a formatter only with a fixed style (no rule toggles), so it would need a second tool for the lint half, and
switching would reformat every file for no rule we lack. The Gradle plugin pins the engine to the catalog version
`ktlint` so `ktlintCheck` and the hook's CLI apply the same rules; install the same ktlint CLI version locally.

detekt carries no formatting: `detekt-formatting` (the ktlint wrapper) is not used and the detekt rules that overlap
ktlint (`MaxLineLength`, `NewLineAtEndOfFile`, `WildcardImport`, `ModifierOrder`, `MatchingDeclarationName`) are off,
so each problem is reported once.

## detekt

`buildUponDefaultConfig = true` with `detekt.yml` on top, `autoCorrect` off, any finding fails the build (detekt 2 has
no `maxIssues`). `detekt` depends on `detektDebug`, so the type-resolved rules (`InjectDispatcher`,
`SuspendFunSwallowedCancellation`) always run. A per-module `detekt-baseline.xml` is used when it exists
(`./gradlew detektBaseline`); none is committed yet. Note that a rule's `excludes` replaces detekt's default list, so
an override repeats the default test globs.

Tuned rules and why:

| Rule | Setting | Reason |
|---|---|---|
| `FunctionNaming` | default `[a-z][a-zA-Z0-9]*`, `ignoreAnnotated: [Composable]` | Composables are PascalCase UI nouns; plain functions stay camelCase (all PascalCase `fun`s in production carry `@Composable` or `@Preview`, checked 2026-12-07) |
| `MagicNumber` | on; ignores `@Composable` / previews, `core/ui/**/theme`, tests, `.kts`; `ignoreEnums` | Timeouts, limits and codes in logic must be named; UI sizes are token-gated by `check-ui-tokens.sh`, and alphas, weights and durations read better inline; theme files are design values |
| `LongParameterList` | 5 function / 7 constructor, default params ignored, `@Composable` exempt | Composable signatures (state, one lambda per event, modifier, slots) are governed by compose-rules instead |
| `LongMethod`, `CyclomaticComplexMethod` | `@Composable` exempt | A screen's layout tree is long by nature; split by readability, not by line count |
| `ReturnCount` | max 3, guard clauses excluded | Early returns for validation are idiomatic |
| `UnusedPrivateFunction` | ignores `@Preview`, `@AedstWindowSizePreviews` | Previews are used by tooling only |
| `UnusedPrivateProperty` | off | detekt 2 alpha false positive on properties read only inside captured lambdas; kotlinc already warns |
| `ForbiddenComment` | only `FIXME:` and `STOPSHIP:` | `TODO` is allowed in the template |
| `ForbiddenImport`, `ForbiddenMethodCall` | Library-First bans | See "Enforced gates" in [library-first/android](/library-first/android) |
| `comments` rule set | off | KDoc completeness is a review concern, not a gate |
| compose-rules `ParameterNaming` | off | Material's own past-tense callback names (`onTabSelected`) |
| compose-rules `PreviewAnnotationNaming` | off | The multipreview is named `@AedstWindowSizePreviews` by policy |
| compose-rules `UnnecessaryLaunchedEffect` | off | Its `SideEffect` replacement has no key and re-runs every recomposition |
| compose-rules `CompositionLocalAllowlist` | three design-system locals | Only theme-provided locals are allowed |

## Android Lint

`LintConvention.kt` (applied by the library and application conventions): `warningsAsErrors`, `abortOnError`,
`checkDependencies`, SARIF reports, `lint.xml` for project-wide severities, and a module `lint-baseline.xml` when one
exists (`./gradlew updateLintBaseline`; none is committed, and a new one needs review because it hides findings).

Compose checks come from the lint rules that AndroidX ships inside the Compose artifacts (runtime, UI, animation,
lifecycle-runtime-compose), so they run wherever Compose is on the classpath: for example `UnrememberedMutableState`,
`CoroutineCreationDuringComposition`, `FlowOperatorInvokedInComposition`, `StateFlowValueCalledInComposition`,
`ModifierParameter`, `ComposableNaming`. With `warningsAsErrors` their warnings fail the build too.

Slack's `com.slack.lint.compose:compose-lint-checks` (1.6.1 on Maven Central) is **not added**: it is a Lint port of
the same rule set compose-rules provides in detekt, so every Compose finding would be reported twice and every tuning
above would need a second, differently named suppression. Adding it is an owner decision (see
[decisions/android](/decisions/android)).

## Konsist architecture tests

`apps/android/konsist` is a JVM module (`aedst.jvm.library`) with only tests; they parse the sources of every module,
so they run without the Android SDK or the generated client. Its `test` task declares all `src/**/*.kt` files as
inputs so it is never wrongly up to date. Rules, each from a documented convention:

- `FeatureLayeringKonsistTest`: inside `com.aedst.feature..`, domain depends on no other layer, data and
  presentation depend only on domain ([architecture](/android/architecture), "The boundary rule"). Known exception:
  `UnreadBadgeViewModel` imports `data.UnreadCountStore`, listed in the test until the store gets a domain port.
- `FeatureNamingKonsistTest`: feature ViewModels live in `presentation` and are `internal`; a repository
  implementation in `data` is named transport + port (`ConnectTaskRepository : TaskRepository`); use cases live in the
  domain package and carry no annotation (no `@Inject`) (`docs/agent/conventions/android.md`).

Cross-feature and core-to-feature edges stay in `scripts/check-feature-boundaries.sh`, which reads the Gradle graph.

## StrictMode

`Application.installDebugStrictMode()` (`core/common`) is the first call in `AedstApplication.onCreate` and
`AedstTvApplication.onCreate`: `detectAll()` for both the thread and the VM policy, `penaltyLog()` only, and only when
the app is debuggable. It is a run-time `FLAG_DEBUGGABLE` check rather than a `src/debug` source set because the
baseline-profile build types (`benchmarkRelease`, `nonMinifiedRelease`) would each need a no-op twin. `penaltyDeath`
is not used: Firebase, Sentry and PostHog read disk on the main thread while starting, so it would kill the debug app
for code we do not own. Expected log noise: untagged OkHttp sockets and cleartext to the emulator host.

## First green run (to do on a machine with the Android SDK)

1. `./gradlew ktlintCheck detekt lintDebug :konsist:test` and fix what is genuinely wrong.
2. For what remains (mostly new `MagicNumber` findings), commit reviewed `detekt-baseline.xml` / `lint-baseline.xml`.
3. If Konsist 1.0.0-beta.1 changed an API used here, fall back to 0.18.1 and record it.
4. Update [status](/status) and the decision row with the result.
