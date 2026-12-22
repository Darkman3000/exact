package exact.android.images

import android.content.Context
import android.content.res.AssetManager
import android.graphics.Bitmap
import exact.android.HttpTransport

internal const val IMAGE_SIZES = false

@Suppress("UNUSED_PARAMETER")
class ImageDemandSpec(
    nodeId: Int,
    url: String,
    widthPx: Int,
    heightPx: Int,
    fit: Int,
    priority: Int,
)

/**
 * Zero-cost no-op `ImageStore` stub compiled into Android APKs that declare no images (`P9`, `LLP 1240.003` D4).
 */
class ImageStore(
    @Suppress("UNUSED_PARAMETER") context: Context,
    @Suppress("UNUSED_PARAMETER") assets: AssetManager,
    @Suppress("UNUSED_PARAMETER") transport: HttpTransport,
    @Suppress("UNUSED_PARAMETER") address: (String) -> String,
    @Suppress("UNUSED_PARAMETER") onBatchReady: () -> Unit,
) {
    @Suppress("UNUSED_PARAMETER")
    internal fun bindImageSizes(
        scene: exact.android.SceneState,
        owner: exact.android.OwnerGate,
        handle: () -> Long,
        drain: (() -> Unit) -> Unit,
    ) {}
    fun drainReadyUrls(@Suppress("UNUSED_PARAMETER") out: MutableList<String>) {}
    fun onTrimMemory(@Suppress("UNUSED_PARAMETER") level: Int) {}
    fun syncSceneNodes(@Suppress("UNUSED_PARAMETER") liveSpecs: List<ImageDemandSpec>) {}
    fun getOrFetch(
        @Suppress("UNUSED_PARAMETER") url: String,
        @Suppress("UNUSED_PARAMETER") reqWidthPx: Int,
        @Suppress("UNUSED_PARAMETER") reqHeightPx: Int,
        @Suppress("UNUSED_PARAMETER") fit: Int = 0,
    ): Bitmap? = null
    fun shutdown() {}
}
