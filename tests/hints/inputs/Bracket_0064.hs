main = operate <$> (select $ from $ \user -> return $ user ^. UserEmail)
