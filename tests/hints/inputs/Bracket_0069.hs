loadCradleOnlyonce = skipManyTill anyMessage (message @PublishDiagnosticsNotification)
