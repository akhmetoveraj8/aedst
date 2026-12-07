package com.aedst.core.common

import android.app.Application
import android.content.pm.ApplicationInfo
import android.os.StrictMode

/**
 * StrictMode for debuggable builds only; every application module (`app`, `app-tv`) calls it first in `onCreate`.
 *
 * Gated at run time on `FLAG_DEBUGGABLE` rather than living in a `src/debug` source set: the baseline-profile plugin
 * adds build types (`benchmarkRelease`, `nonMinifiedRelease`) that would each need their own no-op twin, and a release
 * build is never debuggable, so the policies never run there.
 *
 * Penalty is log only (logcat tag `StrictMode`). `penaltyDeath` is deliberately not used: third-party SDKs started
 * here (Firebase, Sentry, PostHog) read disk on the main thread during initialisation, so a death penalty would make
 * the debug app unusable without telling us anything about our own code. Expected noise from `detectAll()`: untagged
 * sockets (OkHttp does not tag them) and cleartext traffic to the emulator host that the debug network security
 * config allows. Main-thread network access already throws `NetworkOnMainThreadException` on every API level we ship.
 */
public fun Application.installDebugStrictMode() {
    if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0) return
    StrictMode.setThreadPolicy(
        StrictMode.ThreadPolicy.Builder().detectAll().penaltyLog().build(),
    )
    StrictMode.setVmPolicy(
        StrictMode.VmPolicy.Builder().detectAll().penaltyLog().build(),
    )
}
