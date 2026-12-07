package com.aedst.konsist

import com.lemonappdev.konsist.api.Konsist
import com.lemonappdev.konsist.api.architecture.KoArchitectureCreator.assertArchitecture
import com.lemonappdev.konsist.api.architecture.Layer
import org.junit.jupiter.api.Test

/**
 * "Inside a feature, layering is one-directional: presentation -> domain, data -> domain, never domain -> data"
 * (docs/content/android/architecture.md, "The boundary rule, translated"). The Gradle edge already stops the domain
 * module from seeing data; this test adds the direction Gradle cannot see, because data and presentation share one
 * Android module: presentation must not reach into data.
 *
 * Cross-feature and core -> feature edges stay with scripts/check-feature-boundaries.sh (Gradle graph and imports).
 */
class FeatureLayeringKonsistTest {

    @Test
    fun `feature layers depend only on the domain`() {
        Konsist.scopeFromProduction()
            .slice { file -> file.name !in KNOWN_LAYERING_VIOLATIONS }
            .assertArchitecture {
                val domain = Layer("Domain", "com.aedst.feature..domain..")
                val data = Layer("Data", "com.aedst.feature..data..")
                val presentation = Layer("Presentation", "com.aedst.feature..presentation..")

                domain.dependsOnNothing()
                data.dependsOn(domain)
                presentation.dependsOn(domain)
            }
    }

    private companion object {
        /**
         * Files that break the rule today, by file name. Shrink this list; never grow it without a decision row.
         * - UnreadBadgeViewModel (feature/notifications): reads `data.UnreadCountStore` directly; the store needs a
         *   domain port before the exception can go.
         */
        val KNOWN_LAYERING_VIOLATIONS = setOf("UnreadBadgeViewModel")
    }
}
