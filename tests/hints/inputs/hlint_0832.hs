test953 = for [] $ \n -> bar n >>= \case {Just n  -> pure (); Nothing -> baz n}
