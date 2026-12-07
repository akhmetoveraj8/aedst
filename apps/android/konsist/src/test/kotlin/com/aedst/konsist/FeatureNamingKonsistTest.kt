package com.aedst.konsist

import com.lemonappdev.konsist.api.Konsist
import com.lemonappdev.konsist.api.ext.list.withNameEndingWith
import com.lemonappdev.konsist.api.verify.assertTrue
import org.junit.jupiter.api.Test

/**
 * Placement and naming rules of docs/agent/conventions/android.md that a grep cannot express (they need the class
 * declaration, its package and its supertypes). Production sources of `feature/` modules only.
 */
class FeatureNamingKonsistTest {

    private val featureClasses = Konsist.scopeFromProduction()
        .classes()
        .filter { it.resideInPackage("com.aedst.feature..") }

    @Test
    fun `feature ViewModels live in presentation and are internal`() {
        featureClasses.withNameEndingWith("ViewModel").assertTrue {
            it.resideInPackage("com.aedst.feature..presentation..") && it.hasInternalModifier
        }
    }

    @Test
    fun `repository implementations are named after their transport and port, without Impl`() {
        featureClasses
            .filter { it.resideInPackage("com.aedst.feature..data..") }
            .filter { declaration -> declaration.parents().any { it.name.endsWith(REPOSITORY) } }
            .assertTrue { declaration ->
                val ports = declaration.parents().map { it.name }.filter { it.endsWith(REPOSITORY) }
                // `ConnectTaskRepository : TaskRepository`: a transport prefix in front of the port name.
                ports.any { port -> declaration.name.endsWith(port) && declaration.name != port }
            }
    }

    @Test
    fun `use cases live in the domain module and carry no DI annotation`() {
        featureClasses.withNameEndingWith("UseCase").assertTrue {
            // The feature's public *Providers container provides use cases with @Provides; the domain stays DI-free.
            it.resideInPackage("com.aedst.feature..domain..") && it.annotations.isEmpty()
        }
    }

    private companion object {
        const val REPOSITORY = "Repository"
    }
}
