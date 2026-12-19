package com.rustyfiles.ferry

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.os.Build

class FerryApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        createNotificationChannels()
        FerryController.init(this)
    }

    private fun createNotificationChannels() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_SERVICE,
                    "Ferry Background Service",
                    NotificationManager.IMPORTANCE_LOW
                ).apply {
                    description = "Keeps Ferry discovery and transfers active"
                }
            )
            nm.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_OFFERS,
                    "Incoming Transfers",
                    NotificationManager.IMPORTANCE_HIGH
                ).apply {
                    description = "Alerts for incoming file offers and pairing requests"
                }
            )
        }
    }

    companion object {
        const val CHANNEL_SERVICE = "ferry_service"
        const val CHANNEL_OFFERS = "ferry_offers"
    }
}
