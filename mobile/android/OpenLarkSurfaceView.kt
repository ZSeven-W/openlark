package dev.openlark.app

import android.content.Context
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView

class OpenLarkSurfaceView(context: Context) : SurfaceView(context), SurfaceHolder.Callback {
    private var nativeHandle: Long = 0L

    init {
        holder.addCallback(this)
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        val dpr = resources.displayMetrics.density
        nativeHandle = nativeCreate(width.coerceAtLeast(1), height.coerceAtLeast(1), dpr, 0f, 0f)
        nativeAttachSurface(nativeHandle, holder.surface, width.coerceAtLeast(1), height.coerceAtLeast(1), dpr)
        nativeRenderFrame(nativeHandle)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val dpr = resources.displayMetrics.density
        if (nativeHandle != 0L) {
            nativeResize(nativeHandle, width.coerceAtLeast(1), height.coerceAtLeast(1), dpr, 0f, 0f)
            nativeRenderFrame(nativeHandle)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (nativeHandle != 0L) {
            nativeDestroy(nativeHandle)
            nativeHandle = 0L
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (nativeHandle == 0L) return false
        val dpr = resources.displayMetrics.density
        val phase = when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> 0
            MotionEvent.ACTION_MOVE -> 1
            else -> 2
        }
        nativePointer(nativeHandle, phase, event.x / dpr, event.y / dpr)
        nativeRenderFrame(nativeHandle)
        return true
    }

    private external fun nativeCreate(w: Int, h: Int, dpr: Float, safeTop: Float, safeBottom: Float): Long
    private external fun nativeAttachSurface(handle: Long, surface: Surface, w: Int, h: Int, dpr: Float): Int
    private external fun nativeResize(handle: Long, w: Int, h: Int, dpr: Float, safeTop: Float, safeBottom: Float): Int
    private external fun nativePointer(handle: Long, phase: Int, x: Float, y: Float): Int
    private external fun nativeRenderFrame(handle: Long): Int
    private external fun nativeDestroy(handle: Long)

    companion object {
        init {
            System.loadLibrary("openlark_hosts")
        }
    }
}
