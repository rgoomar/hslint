{-# LANGUAGE GeneralizedNewtypeDeriving #-} 
instance Class Int where {newtype MyIO a = MyIO a deriving NewClass}
