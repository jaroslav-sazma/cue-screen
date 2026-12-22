package app.cue.screen.ui

import android.content.res.AssetManager
import android.util.Log
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import app.cue.screen.R
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.LICENSE_ASSET_DIR
import app.cue.screen.screencore.reflowLicense
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.IOException

private const val REPOSITORY = "https://github.com/jaroslav-sazma/cue-screen"
private const val PRIVACY_POLICY = "$REPOSITORY/blob/main/PRIVACY.md"

// The app's version, where its source is, its privacy policy and the licences.
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AboutScreen(onLicenses: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val info = remember(context) { context.packageManager.getPackageInfo(context.packageName, 0) }
    val version = stringResource(R.string.about_version, info.versionName.orEmpty(), info.longVersionCode)
    val rows = listOf(
        Triple(R.string.about_source, R.string.about_source_note) { openLink(context, REPOSITORY) },
        Triple(R.string.about_privacy, R.string.about_privacy_note) { openLink(context, PRIVACY_POLICY) },
        Triple(R.string.licenses_title, R.string.licenses_note, onLicenses),
    )
    Scaffold(
        containerColor = MaterialTheme.colorScheme.surfaceContainer,
        topBar = { BackTopBar(stringResource(R.string.about_title), onBack, colors = listBarColors()) },
    ) { padding ->
        PaneList(Modifier.padding(padding)) {
            item(key = "intro") {
                Intro(
                    title = stringResource(R.string.app_name),
                    lines = listOf(version, stringResource(R.string.about_intro)),
                )
            }
            itemsIndexed(rows, key = { _, row -> row.first }) { index, (label, note, onClick) ->
                SegmentedListItem(
                    onClick = onClick,
                    shapes = ListItemDefaults.segmentedShapes(index, rows.size),
                    supportingContent = { Text(stringResource(note)) },
                ) {
                    Text(stringResource(label))
                }
            }
        }
    }
}

// The assets come from LICENSE, NOTICE and LICENSES/ in the repository root (cue.license-assets) and
// from the core's build (THIRD-PARTY-LICENSES.txt); LicenseNoticesTest keeps this list and those
// files in step.
enum class LicenseNotice(val asset: String, @StringRes val title: Int, @StringRes val covers: Int) {
    NOTICE("NOTICE", R.string.licenses_notice_title, R.string.licenses_notice_covers),
    GPL("LICENSE", R.string.licenses_gpl_title, R.string.licenses_gpl_covers),
    CRATES("THIRD-PARTY-LICENSES.txt", R.string.licenses_crates_title, R.string.licenses_crates_covers),
    APACHE("LICENSES/Apache-2.0.txt", R.string.licenses_apache_title, R.string.licenses_apache_covers),
    MIT("LICENSES/MIT.txt", R.string.licenses_mit_title, R.string.licenses_mit_covers),
    BSD("LICENSES/BSD-3-Clause.txt", R.string.licenses_bsd_title, R.string.licenses_bsd_covers),
    UNICODE("LICENSES/Unicode-3.0.txt", R.string.licenses_unicode_title, R.string.licenses_unicode_covers),
    ZLIB("LICENSES/Zlib.txt", R.string.licenses_zlib_title, R.string.licenses_zlib_covers),
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LicensesScreen(onOpen: (LicenseNotice) -> Unit, onBack: () -> Unit) {
    val notices = LicenseNotice.entries
    Scaffold(
        containerColor = MaterialTheme.colorScheme.surfaceContainer,
        topBar = { BackTopBar(stringResource(R.string.licenses_title), onBack, colors = listBarColors()) },
    ) { padding ->
        PaneList(Modifier.padding(padding)) {
            item(key = "intro") { Intro(title = null, lines = listOf(stringResource(R.string.licenses_intro))) }
            itemsIndexed(notices, key = { _, notice -> notice.name }) { index, notice ->
                SegmentedListItem(
                    onClick = { onOpen(notice) },
                    shapes = ListItemDefaults.segmentedShapes(index, notices.size),
                    supportingContent = { Text(stringResource(notice.covers)) },
                ) {
                    Text(stringResource(notice.title))
                }
            }
        }
    }
}

// The name comes from a saved back stack, which can outlive a notice renamed in a later build.
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LicenseTextScreen(name: String, onBack: () -> Unit) {
    val notice = LicenseNotice.entries.firstOrNull { it.name == name }
    if (notice == null) {
        LaunchedEffect(name) { onBack() }
        return
    }
    val assets = LocalContext.current.assets
    val text by produceState<LicenseText>(LicenseText.Loading, notice, assets) {
        value = readLicenseNotice(assets, notice)?.let(LicenseText::Read) ?: LicenseText.Missing
    }
    Scaffold(topBar = { BackTopBar(title = stringResource(notice.title), onBack = onBack) }) { padding ->
        when (val shown = text) {
            LicenseText.Loading -> Box(
                modifier = Modifier
                    .padding(padding)
                    .fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                LoadingIndicator()
            }
            LicenseText.Missing -> PaneList(Modifier.padding(padding)) {
                item { Intro(title = null, lines = listOf(stringResource(R.string.licenses_missing))) }
            }
            is LicenseText.Read -> SelectionContainer(Modifier.padding(padding)) {
                PaneList(Modifier, gap = Spacing.item) {
                    item(key = "covers") { Note(stringResource(notice.covers)) }
                    items(shown.paragraphs) { Text(it, style = MaterialTheme.typography.bodyMedium) }
                }
            }
        }
    }
}

private sealed interface LicenseText {
    data object Loading : LicenseText
    data object Missing : LicenseText
    data class Read(val paragraphs: List<String>) : LicenseText
}

private suspend fun readLicenseNotice(assets: AssetManager, notice: LicenseNotice): List<String>? =
    withContext(Dispatchers.IO) {
        try {
            reflowLicense(assets.open("$LICENSE_ASSET_DIR/${notice.asset}").bufferedReader().use { it.readText() })
        } catch (failure: IOException) {
            Log.w(TAG, "The license text ${notice.asset} cannot be read (${failure::class.java.simpleName})")
            null
        }
    }

@Composable
private fun PaneList(
    modifier: Modifier,
    gap: Dp = ListItemDefaults.SegmentedGap,
    content: LazyListScope.() -> Unit,
) {
    Box(modifier = modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        LazyColumn(
            modifier = Modifier
                .widthIn(max = Spacing.formWidth)
                .fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = Spacing.screen, vertical = Spacing.item),
            verticalArrangement = Arrangement.spacedBy(gap),
            content = content,
        )
    }
}

@Composable
private fun Intro(title: String?, lines: List<String>) {
    Column(
        modifier = Modifier.padding(bottom = Spacing.item),
        verticalArrangement = Arrangement.spacedBy(Spacing.tight),
    ) {
        title?.let { Text(it, style = MaterialTheme.typography.headlineSmall) }
        lines.forEach { Note(it) }
    }
}

private const val TAG = "CueScreen"
