package com.aedst.android

import android.app.Application
import androidx.work.Configuration
import com.aedst.core.common.AppInitializer
import com.aedst.core.common.GraphProvider
import com.aedst.core.common.installDebugStrictMode
import dev.zacsweers.metro.createGraphFactory

class AedstApplication :
    Application(),
    Configuration.Provider,
    GraphProvider {

    /** Created before anything else runs: Activities, Services and WorkManager read it. */
    val appGraph: AppGraph by lazy { createGraphFactory<AppGraph.Factory>().create(this) }

    override val graph: Any get() = appGraph

    /** On-demand WorkManager init (auto-initialiser removed in the manifest) so `@AssistedInject` workers are injectable. */
    override val workManagerConfiguration: Configuration
        get() = Configuration.Builder().setWorkerFactory(appGraph.workerFactory).build()

    override fun onCreate() {
        super.onCreate()
        installDebugStrictMode()
        // Start-up work contributed by modules (telemetry first), so `app/` never imports a feature's internals just
        // to start it.
        appGraph.initializers.sortedBy(AppInitializer::priority).forEach(AppInitializer::initialize)
    }
}
